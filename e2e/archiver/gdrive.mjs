import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { ProxyAgent } from "undici";

const DRIVE_API = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD_API = "https://www.googleapis.com/upload/drive/v3";
const OAUTH_TOKEN_URL = "https://oauth2.googleapis.com/token";
const DEFAULT_RETENTION_DAYS = 90;

function normalizeProxyUrl(value) {
  const trimmed = String(value || "").trim();
  if (!trimmed) return null;
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return `http://${trimmed}`;
}

/**
 * Parses Windows HKCU Internet Settings `ProxyServer` registry value.
 * Supports multi-protocol strings such as:
 *   "http=127.0.0.1:7890;https=127.0.0.1:7891;ftp=127.0.0.1:7892"
 * Prioritizes `https=`, then `http=`, and falls back to plain `host:port` or URL.
 */
export function parseWindowsProxyServer(raw) {
  const trimmed = String(raw || "").trim();
  if (!trimmed) return null;

  if (trimmed.includes("=")) {
    const map = {};
    for (const part of trimmed.split(";")) {
      const eqIdx = part.indexOf("=");
      if (eqIdx <= 0) continue;
      const proto = part.slice(0, eqIdx).trim().toLowerCase();
      const addr = part.slice(eqIdx + 1).trim();
      if (proto && addr) {
        map[proto] = addr;
      }
    }
    const chosen = map.https || map.http;
    return chosen ? normalizeProxyUrl(chosen) : null;
  }

  return normalizeProxyUrl(trimmed);
}

/**
 * Resolves proxy URL from environment variables (case-insensitive:
 * HTTPS_PROXY / https_proxy / HTTP_PROXY / http_proxy), optionally falling back
 * to Windows system proxy.
 */
export function resolveProxyUrl(
  env = process.env,
  { windowsProxy = null } = {}
) {
  const fromEnv =
    env.HTTPS_PROXY ||
    env.https_proxy ||
    env.HTTP_PROXY ||
    env.http_proxy ||
    "";
  if (fromEnv.trim()) {
    return normalizeProxyUrl(fromEnv);
  }
  return windowsProxy ? normalizeProxyUrl(windowsProxy) : null;
}

/**
 * Auto-detects Windows system proxy from HKCU Internet Settings when running locally
 * without explicit HTTPS_PROXY / https_proxy / HTTP_PROXY / http_proxy env vars.
 */
export function detectWindowsSystemProxy(env = process.env) {
  if (process.platform !== "win32") return null;
  if (resolveProxyUrl(env)) return null;
  try {
    const enabled = execSync(
      'reg query "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings" /v ProxyEnable',
      { stdio: ["ignore", "pipe", "ignore"] }
    ).toString("utf8");
    if (!/0x1\b/i.test(enabled)) return null;
    const serverOut = execSync(
      'reg query "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings" /v ProxyServer',
      { stdio: ["ignore", "pipe", "ignore"] }
    ).toString("utf8");
    const match = serverOut.match(/ProxyServer\s+REG_SZ\s+([^\r\n]+)/i);
    if (!match) return null;
    return parseWindowsProxyServer(match[1]);
  } catch {
    return null;
  }
}

export function resolveProxyDispatcher(env = process.env) {
  const envProxy = resolveProxyUrl(env);
  const proxyUrl = envProxy || detectWindowsSystemProxy(env);
  if (!proxyUrl) {
    return { proxyUrl: null, dispatcher: undefined };
  }
  return { proxyUrl, dispatcher: new ProxyAgent(proxyUrl) };
}

/**
 * Determines whether a Drive run folder is eligible for 90-day retention pruning.
 * Always skips `release-gate` and `v*` release tag folders.
 */
export function shouldPruneArchiveFolder(folderName, createdTimeIso, nowMs = Date.now(), retentionDays = DEFAULT_RETENTION_DAYS) {
  if (!folderName) return false;
  if (/^release-gate\b/i.test(folderName) || /^v\d+/i.test(folderName) || folderName.includes("release-gate")) {
    return false;
  }
  const createdMs = Date.parse(createdTimeIso);
  if (!Number.isFinite(createdMs)) return false;
  const maxAgeMs = retentionDays * 24 * 60 * 60 * 1000;
  return nowMs - createdMs > maxAgeMs;
}

export function getDriveAuthConfig(env = process.env) {
  const clientId = env.GDRIVE_CLIENT_ID || "";
  const clientSecret = env.GDRIVE_CLIENT_SECRET || "";
  const refreshToken = env.GDRIVE_REFRESH_TOKEN || "";
  const rootFolderId = env.GDRIVE_ROOT_FOLDER_ID || "";
  if (!clientId || !clientSecret || !refreshToken) {
    return null;
  }
  return { clientId, clientSecret, refreshToken, rootFolderId };
}

async function fetchAccessToken(config, dispatcher) {
  const body = new URLSearchParams({
    client_id: config.clientId,
    client_secret: config.clientSecret,
    refresh_token: config.refreshToken,
    grant_type: "refresh_token",
  });
  const resp = await fetch(OAUTH_TOKEN_URL, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body,
    ...(dispatcher ? { dispatcher } : {}),
  });
  if (!resp.ok) {
    throw new Error(`Google OAuth token refresh failed (${resp.status}): ${await resp.text()}`);
  }
  const data = await resp.json();
  return data.access_token;
}

async function ensureDriveFolder(accessToken, name, parentId, dispatcher) {
  const safeName = name.replace(/'/g, "\\'");
  const parentClause = parentId ? ` and '${parentId}' in parents` : "";
  const q = `mimeType='application/vnd.google-apps.folder' and name='${safeName}' and trashed=false${parentClause}`;
  const searchResp = await fetch(
    `${DRIVE_API}/files?q=${encodeURIComponent(q)}&fields=files(id,name)&pageSize=1`,
    {
      headers: { Authorization: `Bearer ${accessToken}` },
      ...(dispatcher ? { dispatcher } : {}),
    }
  );
  if (searchResp.ok) {
    const searchJson = await searchResp.json();
    if (searchJson.files?.[0]?.id) {
      return searchJson.files[0].id;
    }
  }
  const meta = {
    name,
    mimeType: "application/vnd.google-apps.folder",
    ...(parentId ? { parents: [parentId] } : {}),
  };
  const createResp = await fetch(`${DRIVE_API}/files?fields=id`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(meta),
    ...(dispatcher ? { dispatcher } : {}),
  });
  if (!createResp.ok) {
    throw new Error(`Failed to create Drive folder ${name} (${createResp.status})`);
  }
  const created = await createResp.json();
  return created.id;
}

async function uploadSingleFile(accessToken, filePath, parentId, dispatcher) {
  const fileName = path.basename(filePath);
  const content = fs.readFileSync(filePath);
  const boundary = `daynote-e2e-${Date.now().toString(36)}`;
  const metadata = JSON.stringify({ name: fileName, parents: [parentId] });

  const headerPart = Buffer.from(
    `--${boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${metadata}\r\n--${boundary}\r\nContent-Type: application/octet-stream\r\n\r\n`,
    "utf8"
  );
  const footerPart = Buffer.from(`\r\n--${boundary}--`, "utf8");
  const multipartBody = Buffer.concat([headerPart, content, footerPart]);

  const resp = await fetch(`${DRIVE_UPLOAD_API}/files?uploadType=multipart&fields=id,name`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": `multipart/related; boundary=${boundary}`,
    },
    body: multipartBody,
    ...(dispatcher ? { dispatcher } : {}),
  });
  if (!resp.ok) {
    throw new Error(`Drive upload failed for ${fileName} (${resp.status})`);
  }
  return await resp.json();
}

async function uploadDirectoryRecursive(accessToken, localDir, parentFolderId, dispatcher) {
  let uploadedCount = 0;
  for (const entry of fs.readdirSync(localDir, { withFileTypes: true })) {
    const full = path.join(localDir, entry.name);
    if (entry.isDirectory()) {
      const subId = await ensureDriveFolder(accessToken, entry.name, parentFolderId, dispatcher);
      uploadedCount += await uploadDirectoryRecursive(accessToken, full, subId, dispatcher);
    } else if (entry.isFile()) {
      await uploadSingleFile(accessToken, full, parentFolderId, dispatcher);
      uploadedCount += 1;
    }
  }
  return uploadedCount;
}

async function pruneOldRunFolders(accessToken, suiteFolderId, retentionDays = DEFAULT_RETENTION_DAYS, dispatcher) {
  const q = `mimeType='application/vnd.google-apps.folder' and '${suiteFolderId}' in parents and trashed=false`;
  const resp = await fetch(
    `${DRIVE_API}/files?q=${encodeURIComponent(q)}&fields=files(id,name,createdTime)&pageSize=100`,
    {
      headers: { Authorization: `Bearer ${accessToken}` },
      ...(dispatcher ? { dispatcher } : {}),
    }
  );
  if (!resp.ok) return 0;
  const data = await resp.json();
  let pruned = 0;
  for (const folder of data.files || []) {
    if (shouldPruneArchiveFolder(folder.name, folder.createdTime, Date.now(), retentionDays)) {
      const trashResp = await fetch(`${DRIVE_API}/files/${folder.id}`, {
        method: "PATCH",
        headers: {
          Authorization: `Bearer ${accessToken}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ trashed: true }),
        ...(dispatcher ? { dispatcher } : {}),
      });
      if (trashResp.ok) pruned += 1;
    }
  }
  return pruned;
}

export async function uploadBundleToDrive({ localBundleDir, suiteName, runLabel }) {
  const config = getDriveAuthConfig();
  if (!config) {
    return { skipped: true, reason: "GDRIVE_CLIENT_ID / GDRIVE_CLIENT_SECRET / GDRIVE_REFRESH_TOKEN not configured" };
  }

  const { dispatcher } = resolveProxyDispatcher(process.env);
  try {
    const accessToken = await fetchAccessToken(config, dispatcher);
    const rootId = config.rootFolderId || (await ensureDriveFolder(accessToken, "DayNote-E2E-Archives", null, dispatcher));
    const suiteFolderId = await ensureDriveFolder(accessToken, suiteName, rootId, dispatcher);
    const runFolderId = await ensureDriveFolder(accessToken, runLabel, suiteFolderId, dispatcher);
    const uploadedFiles = await uploadDirectoryRecursive(accessToken, localBundleDir, runFolderId, dispatcher);
    const prunedFolders = await pruneOldRunFolders(accessToken, suiteFolderId, DEFAULT_RETENTION_DAYS, dispatcher);

    return {
      skipped: false,
      runFolderId,
      uploadedFiles,
      prunedFolders,
      drivePath: `${suiteName}/${runLabel}`,
    };
  } finally {
    if (dispatcher && typeof dispatcher.close === "function") {
      await dispatcher.close();
    }
  }
}
