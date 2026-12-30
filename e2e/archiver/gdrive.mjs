import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const DRIVE_API = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD_API = "https://www.googleapis.com/upload/drive/v3";
const OAUTH_TOKEN_URL = "https://oauth2.googleapis.com/token";
const DEFAULT_RETENTION_DAYS = 90;

/**
 * Auto-detects Windows system proxy from HKCU Internet Settings when running locally
 * without explicit HTTPS_PROXY / HTTP_PROXY env vars.
 */
export function detectWindowsSystemProxy() {
  if (process.platform !== "win32") return null;
  if (process.env.HTTPS_PROXY || process.env.HTTP_PROXY) return null;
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
    const raw = match[1].trim();
    return raw.startsWith("http://") || raw.startsWith("https://") ? raw : `http://${raw}`;
  } catch {
    return null;
  }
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

async function fetchAccessToken(config) {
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
  });
  if (!resp.ok) {
    throw new Error(`Google OAuth token refresh failed (${resp.status}): ${await resp.text()}`);
  }
  const data = await resp.json();
  return data.access_token;
}

async function ensureDriveFolder(accessToken, name, parentId) {
  const safeName = name.replace(/'/g, "\\'");
  const parentClause = parentId ? ` and '${parentId}' in parents` : "";
  const q = `mimeType='application/vnd.google-apps.folder' and name='${safeName}' and trashed=false${parentClause}`;
  const searchResp = await fetch(
    `${DRIVE_API}/files?q=${encodeURIComponent(q)}&fields=files(id,name)&pageSize=1`,
    { headers: { Authorization: `Bearer ${accessToken}` } }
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
  });
  if (!createResp.ok) {
    throw new Error(`Failed to create Drive folder ${name} (${createResp.status})`);
  }
  const created = await createResp.json();
  return created.id;
}

async function uploadSingleFile(accessToken, filePath, parentId) {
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
  });
  if (!resp.ok) {
    throw new Error(`Drive upload failed for ${fileName} (${resp.status})`);
  }
  return await resp.json();
}

async function uploadDirectoryRecursive(accessToken, localDir, parentFolderId) {
  let uploadedCount = 0;
  for (const entry of fs.readdirSync(localDir, { withFileTypes: true })) {
    const full = path.join(localDir, entry.name);
    if (entry.isDirectory()) {
      const subId = await ensureDriveFolder(accessToken, entry.name, parentFolderId);
      uploadedCount += await uploadDirectoryRecursive(accessToken, full, subId);
    } else if (entry.isFile()) {
      await uploadSingleFile(accessToken, full, parentFolderId);
      uploadedCount += 1;
    }
  }
  return uploadedCount;
}

async function pruneOldRunFolders(accessToken, suiteFolderId, retentionDays = DEFAULT_RETENTION_DAYS) {
  const q = `mimeType='application/vnd.google-apps.folder' and '${suiteFolderId}' in parents and trashed=false`;
  const resp = await fetch(
    `${DRIVE_API}/files?q=${encodeURIComponent(q)}&fields=files(id,name,createdTime)&pageSize=100`,
    { headers: { Authorization: `Bearer ${accessToken}` } }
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

  const detectedProxy = detectWindowsSystemProxy();
  if (detectedProxy && !process.env.HTTPS_PROXY) {
    process.env.HTTPS_PROXY = detectedProxy;
    process.env.NODE_USE_ENV_PROXY = process.env.NODE_USE_ENV_PROXY || "1";
  }

  const accessToken = await fetchAccessToken(config);
  const rootId = config.rootFolderId || (await ensureDriveFolder(accessToken, "DayNote-E2E-Archives", null));
  const suiteFolderId = await ensureDriveFolder(accessToken, suiteName, rootId);
  const runFolderId = await ensureDriveFolder(accessToken, runLabel, suiteFolderId);
  const uploadedFiles = await uploadDirectoryRecursive(accessToken, localBundleDir, runFolderId);
  const prunedFolders = await pruneOldRunFolders(accessToken, suiteFolderId, DEFAULT_RETENTION_DAYS);

  return {
    skipped: false,
    runFolderId,
    uploadedFiles,
    prunedFolders,
    drivePath: `${suiteName}/${runLabel}`,
  };
}
