#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  applyListingConfigToSubmission,
  applyReleaseNotesToSubmission,
  extractListingDraftFromSubmission,
  extractLocaleReleaseNotes,
  normalizeFileUploadUrl,
  validateStoreListingConfig,
} from "./msstore-lib.mjs";

const DEFAULT_APP_ID = "9P3XSNWM5Q2J";
const API_BASE = "https://manage.devcenter.microsoft.com/v1.0/my";
const POLL_INTERVAL_MS = 10_000;
const MAX_POLL_ATTEMPTS = 36; // 6 minutes max

function maskSecret(value) {
  if (!value) return;
  if (process.env.GITHUB_ACTIONS === "true") {
    console.log(`::add-mask::${value}`);
  }
}

function appendStepSummary(markdown) {
  const summaryFile = process.env.GITHUB_STEP_SUMMARY;
  if (!summaryFile) return;
  fs.appendFileSync(summaryFile, `${markdown}\n`, "utf8");
}

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const flags = {};
  for (let i = 0; i < rest.length; i += 1) {
    const arg = rest[i];
    if (!arg.startsWith("--")) {
      continue;
    }
    const eqIndex = arg.indexOf("=");
    if (eqIndex !== -1) {
      flags[arg.slice(2, eqIndex)] = arg.slice(eqIndex + 1);
      continue;
    }
    const key = arg.slice(2);
    const next = rest[i + 1];
    if (next !== undefined && !next.startsWith("--")) {
      flags[key] = next;
      i += 1;
    } else {
      flags[key] = true;
    }
  }
  return { command, flags };
}

function parseBool(value, defaultValue = false) {
  if (value === undefined) return defaultValue;
  if (typeof value === "boolean") return value;
  const normalized = String(value).trim().toLowerCase();
  if (normalized === "true" || normalized === "1" || normalized === "yes") return true;
  if (normalized === "false" || normalized === "0" || normalized === "no") return false;
  return defaultValue;
}

function requireEnv(name) {
  const val = process.env[name];
  if (!val?.trim()) {
    throw new Error(`Missing required environment variable: ${name}`);
  }
  return val.trim();
}

async function getAccessToken() {
  const tenantId = requireEnv("MSSTORE_TENANT_ID");
  const clientId = requireEnv("MSSTORE_CLIENT_ID");
  const clientSecret = requireEnv("MSSTORE_CLIENT_SECRET");

  const tokenUrl = `https://login.microsoftonline.com/${encodeURIComponent(tenantId)}/oauth2/token`;
  const body = new URLSearchParams({
    grant_type: "client_credentials",
    client_id: clientId,
    client_secret: clientSecret,
    resource: "https://manage.devcenter.microsoft.com",
  });

  const res = await fetch(tokenUrl, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded; charset=utf-8" },
    body,
  });

  if (!res.ok) {
    const text = await res.text();
    throw new Error(`Failed to obtain Azure AD access token (${res.status}): ${text.slice(0, 500)}`);
  }

  const data = await res.json();
  if (!data.access_token) {
    throw new Error("Azure AD token response did not include access_token.");
  }
  maskSecret(data.access_token);
  return data.access_token;
}

async function apiRequest(token, method, apiPath, jsonBody) {
  const url = `${API_BASE}${apiPath}`;
  const headers = {
    Authorization: `Bearer ${token}`,
  };
  const init = { method, headers };

  if (jsonBody !== undefined) {
    headers["Content-Type"] = "application/json; charset=utf-8";
    init.body = JSON.stringify(jsonBody);
  }

  const res = await fetch(url, init);
  const rawText = await res.text();

  if (!res.ok) {
    throw new Error(
      `Microsoft Store API ${method} ${apiPath} failed (${res.status}): ${rawText.slice(0, 1200)}`
    );
  }

  if (!rawText) {
    return null;
  }

  const parsed = JSON.parse(rawText);
  if (parsed && typeof parsed.fileUploadUrl === "string") {
    maskSecret(parsed.fileUploadUrl);
  }
  return parsed;
}

function createZipArchive(baseDir, relativeFiles, zipPath) {
  if (fs.existsSync(zipPath)) {
    fs.rmSync(zipPath, { force: true });
  }

  // Verify every file exists before zipping
  for (const rel of relativeFiles) {
    const abs = path.resolve(baseDir, rel);
    if (!fs.existsSync(abs) || !fs.statSync(abs).isFile()) {
      throw new Error(`Screenshot file not found: ${path.join(baseDir, rel)}`);
    }
  }

  if (process.platform === "win32") {
    // Use Python zipfile on Windows if available, otherwise PowerShell System.IO.Compression
    const psScript = `
      Add-Type -AssemblyName System.IO.Compression
      Add-Type -AssemblyName System.IO.Compression.FileSystem
      $zip = [System.IO.Compression.ZipFile]::Open($args[0], [System.IO.Compression.ZipArchiveMode]::Create)
      try {
        $baseDir = $args[1]
        for ($i = 2; $i -lt $args.Length; $i++) {
          $rel = $args[$i]
          $full = Join-Path $baseDir $rel
          $entryName = $rel -replace '\\\\', '/'
          [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $full, $entryName, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
      } finally {
        $zip.Dispose()
      }
    `;
    execFileSync("pwsh", ["-NoProfile", "-Command", psScript, zipPath, baseDir, ...relativeFiles], {
      stdio: "inherit",
    });
    return;
  }

  // Linux / macOS: prefer `zip` CLI, fallback to `python3 -m zipfile`
  try {
    execFileSync("zip", ["-q", zipPath, ...relativeFiles], {
      cwd: baseDir,
      stdio: "inherit",
    });
  } catch {
    execFileSync(
      "python3",
      [
        "-c",
        `import sys, zipfile, os
zip_path, base_dir = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as zf:
    for rel in sys.argv[3:]:
        zf.write(os.path.join(base_dir, rel), rel.replace("\\\\", "/"))`,
        zipPath,
        baseDir,
        ...relativeFiles,
      ],
      { stdio: "inherit" }
    );
  }
}

async function uploadZipToBlob(fileUploadUrl, zipPath) {
  const normalizedUrl = normalizeFileUploadUrl(fileUploadUrl);
  maskSecret(normalizedUrl);
  const buffer = fs.readFileSync(zipPath);

  const res = await fetch(normalizedUrl, {
    method: "PUT",
    headers: {
      "x-ms-blob-type": "BlockBlob",
      "Content-Type": "application/zip",
      "Content-Length": String(buffer.length),
    },
    body: buffer,
  });

  if (res.status !== 201 && !res.ok) {
    const errText = await res.text();
    throw new Error(
      `Failed to upload asset ZIP to Azure Blob Storage (${res.status}): ${errText.slice(0, 600)}`
    );
  }
}

async function commitAndPollSubmission(token, appId, submissionId, shouldPoll) {
  console.log(`Committing Microsoft Store submission ${submissionId}...`);
  await apiRequest(token, "POST", `/applications/${appId}/submissions/${submissionId}/commit`);

  if (!shouldPoll) {
    console.log("Commit requested (polling disabled).");
    return { status: "CommitStarted" };
  }

  for (let attempt = 1; attempt <= MAX_POLL_ATTEMPTS; attempt += 1) {
    const statusRes = await apiRequest(
      token,
      "GET",
      `/applications/${appId}/submissions/${submissionId}/status`
    );
    const status = statusRes?.status || "Unknown";
    console.log(`[Poll ${attempt}/${MAX_POLL_ATTEMPTS}] Submission status: ${status}`);

    if (status === "CommitFailed") {
      const errors = statusRes?.statusDetails?.errors || [];
      const formatted = errors
        .map((err) => `- [${err.code || "Error"}] ${err.details || JSON.stringify(err)}`)
        .join("\n");
      throw new Error(
        `Submission ${submissionId} failed commit validation:\n${formatted || JSON.stringify(statusRes?.statusDetails || {})}`
      );
    }

    if (status !== "CommitStarted" && status !== "PendingCommit") {
      return statusRes;
    }

    await new Promise((resolve) => setTimeout(resolve, POLL_INTERVAL_MS));
  }

  throw new Error(
    `Timed out waiting for submission ${submissionId} to leave CommitStarted status.`
  );
}

async function handleSyncReleaseNotes(flags) {
  const appId = flags["app-id"] || process.env.MSSTORE_APP_ID || DEFAULT_APP_ID;
  const releaseBodyFile = flags["release-body-file"];
  const shouldCommit = parseBool(flags.commit, false);
  const shouldPoll = parseBool(flags.poll, true);

  if (!releaseBodyFile) {
    throw new Error("sync-release-notes requires --release-body-file <path>");
  }

  const rawBody = fs.existsSync(releaseBodyFile) ? fs.readFileSync(releaseBodyFile, "utf8").replace(/^\uFEFF/, "") : "";
  const parsedNotes = extractLocaleReleaseNotes(rawBody);

  const token = await getAccessToken();
  const app = await apiRequest(token, "GET", `/applications/${appId}`);
  const pending = app?.pendingApplicationSubmission;

  if (!pending?.id) {
    throw new Error(
      `No pendingApplicationSubmission found for app ${appId}. Ensure 'msstore publish --noCommit' ran first.`
    );
  }

  const submissionId = pending.id;
  console.log(`Found pending draft submission: ${submissionId}`);

  let updatedLocales = [];
  if (!parsedNotes.zh && !parsedNotes.en && !parsedNotes.fallback) {
    console.warn("::warning::GitHub Release body is empty; skipping ReleaseNotes update.");
  } else {
    const submission = await apiRequest(
      token,
      "GET",
      `/applications/${appId}/submissions/${submissionId}`
    );
    const result = applyReleaseNotesToSubmission(submission, parsedNotes);
    updatedLocales = result.updatedLocales;

    if (updatedLocales.length === 0) {
      console.warn("::warning::No matching listings found to update ReleaseNotes.");
    } else {
      await apiRequest(
        token,
        "PUT",
        `/applications/${appId}/submissions/${submissionId}`,
        result.submission
      );
      for (const item of updatedLocales) {
        console.log(`Updated ReleaseNotes for locale '${item.locale}' (${item.length} chars).`);
      }
    }
  }

  let finalStatus = "PendingCommit (draft)";
  if (shouldCommit) {
    const pollRes = await commitAndPollSubmission(token, appId, submissionId, shouldPoll);
    finalStatus = pollRes?.status || "Committed";
  } else {
    console.log(
      `Draft-only mode enabled: submission ${submissionId} left as PendingCommit in Partner Center.`
    );
    console.log(
      "Note: Do not edit an API-created draft in Partner Center if you plan to commit it via API later."
    );
  }

  appendStepSummary(
    [
      "### Microsoft Store Submission Summary",
      `- **App ID**: \`${appId}\``,
      `- **Submission ID**: \`${submissionId}\``,
      `- **Mode**: ${shouldCommit ? "Publish (committed)" : "Draft only (not committed)"}`,
      `- **Status**: \`${finalStatus}\``,
      `- **ReleaseNotes synced**: ${
        updatedLocales.length > 0
          ? updatedLocales.map((l) => `\`${l.locale}\` (${l.length} chars)`).join(", ")
          : "none (empty release body)"
      }`,
    ].join("\n")
  );
}

async function handlePull(flags) {
  const appId = flags["app-id"] || process.env.MSSTORE_APP_ID || DEFAULT_APP_ID;
  const outDir = flags["out-dir"] || "packaging/msix/store-listing";

  const token = await getAccessToken();
  const app = await apiRequest(token, "GET", `/applications/${appId}`);
  const targetRef = app?.pendingApplicationSubmission || app?.lastPublishedApplicationSubmission;

  if (!targetRef?.id) {
    throw new Error(`No published or pending submission found for app ${appId}.`);
  }

  const sourceKind = app?.pendingApplicationSubmission ? "pending" : "lastPublished";
  console.log(`Fetching ${sourceKind} submission ${targetRef.id} for app ${appId}...`);
  const submission = await apiRequest(
    token,
    "GET",
    `/applications/${appId}/submissions/${targetRef.id}`
  );

  const draft = extractListingDraftFromSubmission(submission);
  fs.mkdirSync(outDir, { recursive: true });
  const outPath = path.join(outDir, "listing.json");
  fs.writeFileSync(outPath, `${JSON.stringify(draft, null, 2)}\n`, "utf8");

  const locales = Object.keys(draft.listings);
  console.log(`Exported baseline listing to ${outPath} (locales: ${locales.join(", ")}).`);
  appendStepSummary(
    [
      "### Microsoft Store Baseline Export",
      `- **App ID**: \`${appId}\``,
      `- **Source Submission**: \`${targetRef.id}\` (${sourceKind})`,
      `- **Locales**: ${locales.map((l) => `\`${l}\``).join(", ")}`,
      `- **Output**: \`${outPath}\``,
    ].join("\n")
  );
}

async function handleSyncListing(flags) {
  const appId = flags["app-id"] || process.env.MSSTORE_APP_ID || DEFAULT_APP_ID;
  const dir = flags.dir || "packaging/msix/store-listing";
  const syncText = parseBool(flags["sync-text"], true);
  const syncScreenshots = parseBool(flags["sync-screenshots"], false);
  const shouldCommit = parseBool(flags.commit, false);
  const shouldPoll = parseBool(flags.poll, true);

  if (!syncText && !syncScreenshots) {
    throw new Error(
      "Nothing to sync: at least one of --sync-text or --sync-screenshots must be true."
    );
  }

  const listingPath = path.join(dir, "listing.json");
  if (!fs.existsSync(listingPath)) {
    throw new Error(`Store listing config not found: ${listingPath}`);
  }

  const config = JSON.parse(fs.readFileSync(listingPath, "utf8"));
  const validation = validateStoreListingConfig(config, { syncText, syncScreenshots });
  for (const warn of validation.warnings) {
    console.warn(`::warning::${warn}`);
  }
  if (validation.errors.length > 0) {
    throw new Error(`Listing config validation failed:\n- ${validation.errors.join("\n- ")}`);
  }

  // Verify local screenshot files exist before touching Partner Center API
  if (syncScreenshots) {
    for (const [locale, entry] of Object.entries(config.listings || {})) {
      for (const shot of entry.screenshots || []) {
        const abs = path.resolve(dir, shot.file);
        if (!fs.existsSync(abs) || !fs.statSync(abs).isFile()) {
          throw new Error(`Missing screenshot file for locale '${locale}': ${path.join(dir, shot.file)}`);
        }
      }
    }
  }

  const token = await getAccessToken();
  const app = await apiRequest(token, "GET", `/applications/${appId}`);
  if (app?.pendingApplicationSubmission?.id) {
    const existingId = app.pendingApplicationSubmission.id;
    const statusRes = await apiRequest(
      token,
      "GET",
      `/applications/${appId}/submissions/${existingId}/status`
    );
    throw new Error(
      `Conflict: app ${appId} already has a pending submission (${existingId}, status: ${statusRes?.status || "unknown"}). Complete or delete it in Partner Center before syncing listing updates.`
    );
  }

  console.log(`Creating a new draft submission cloned from the last published version...`);
  const created = await apiRequest(token, "POST", `/applications/${appId}/submissions`);
  const submissionId = created?.id;
  if (!submissionId) {
    throw new Error("POST /submissions did not return a submission id.");
  }
  console.log(`Created draft submission: ${submissionId}`);

  const patched = applyListingConfigToSubmission(created, config, {
    syncText,
    syncScreenshots,
  });

  for (const warn of patched.warnings) {
    console.warn(`::warning::${warn}`);
  }

  if (patched.updatedTextLocales.length === 0 && patched.updatedScreenshotLocales.length === 0) {
    console.warn("::warning::No listing fields or screenshots were updated; deleting empty draft.");
    await apiRequest(token, "DELETE", `/applications/${appId}/submissions/${submissionId}`);
    throw new Error("Aborted: no matching locales or screenshot files were applied.");
  }

  // Microsoft Store API requires PUT submission JSON BEFORE uploading asset ZIP to fileUploadUrl
  await apiRequest(
    token,
    "PUT",
    `/applications/${appId}/submissions/${submissionId}`,
    patched.submission
  );
  console.log("Updated draft submission metadata.");

  if (patched.filesToZip.length > 0) {
    const tmpZip = path.join(os.tmpdir(), `msstore-assets-${submissionId}.zip`);
    try {
      console.log(`Packing ${patched.filesToZip.length} screenshot(s) into ZIP archive...`);
      createZipArchive(dir, patched.filesToZip, tmpZip);
      console.log("Uploading screenshot archive to Azure Blob Storage...");
      await uploadZipToBlob(created.fileUploadUrl, tmpZip);
      console.log("Screenshot archive uploaded successfully.");
    } finally {
      fs.rmSync(tmpZip, { force: true });
    }
  }

  let finalStatus = "PendingCommit (draft)";
  if (shouldCommit) {
    const pollRes = await commitAndPollSubmission(token, appId, submissionId, shouldPoll);
    finalStatus = pollRes?.status || "Committed";
  } else {
    console.log(
      `Draft-only mode enabled: submission ${submissionId} is ready for preview in Partner Center.`
    );
  }

  appendStepSummary(
    [
      "### Microsoft Store Listing Sync Summary",
      `- **App ID**: \`${appId}\``,
      `- **Submission ID**: \`${submissionId}\``,
      `- **Mode**: ${shouldCommit ? "Publish (committed)" : "Draft only (not committed)"}`,
      `- **Status**: \`${finalStatus}\``,
      `- **Text synced**: ${
        patched.updatedTextLocales.length > 0
          ? patched.updatedTextLocales.map((l) => `\`${l}\``).join(", ")
          : "no"
      }`,
      `- **Screenshots synced**: ${
        patched.updatedScreenshotLocales.length > 0
          ? patched.updatedScreenshotLocales.map((s) => `\`${s.locale}\` (${s.count})`).join(", ")
          : "no"
      }`,
    ].join("\n")
  );
}

async function main() {
  const { command, flags } = parseArgs(process.argv.slice(2));

  switch (command) {
    case "sync-release-notes":
      await handleSyncReleaseNotes(flags);
      break;
    case "pull":
      await handlePull(flags);
      break;
    case "sync-listing":
      await handleSyncListing(flags);
      break;
    default:
      console.error(
        [
          "Usage:",
          "  node scripts/msstore-sync.mjs sync-release-notes --release-body-file <path> [--commit] [--poll]",
          "  node scripts/msstore-sync.mjs pull [--out-dir packaging/msix/store-listing]",
          "  node scripts/msstore-sync.mjs sync-listing [--dir packaging/msix/store-listing] [--sync-text true|false] [--sync-screenshots true|false] [--commit] [--poll]",
        ].join("\n")
      );
      process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error(`::error::${err instanceof Error ? err.message : String(err)}`);
  process.exitCode = 1;
});
