#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_E2E_ROOT = path.resolve(__dirname, "..");
const DEFAULT_REPO_ROOT = path.resolve(DEFAULT_E2E_ROOT, "..");

const VALID_SUITES = new Set(["mock", "desktop", "all"]);
const VALID_SCOPES = new Set(["smoke", "golden", "full"]);

/**
 * Loads KEY=VALUE pairs from a dotenv file into targetEnv without overwriting
 * existing keys. Supports blank lines, # comments, optional `export ` prefix,
 * and single/double quoted values.
 */
export function loadEnvFile(filePath, targetEnv = process.env) {
  if (!filePath || !fs.existsSync(filePath)) return 0;
  const content = fs.readFileSync(filePath, "utf8");
  let loaded = 0;

  for (const rawLine of content.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;

    const line = trimmed.startsWith("export ") ? trimmed.slice(7).trim() : trimmed;
    const eqIndex = line.indexOf("=");
    if (eqIndex <= 0) continue;

    const key = line.slice(0, eqIndex).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) continue;
    if (targetEnv[key] !== undefined) continue;

    let value = line.slice(eqIndex + 1).trim();
    if (
      (value.startsWith('"') && value.endsWith('"') && value.length >= 2) ||
      (value.startsWith("'") && value.endsWith("'") && value.length >= 2)
    ) {
      const quote = value[0];
      value = value.slice(1, -1);
      if (quote === '"') {
        value = value
          .replace(/\\n/g, "\n")
          .replace(/\\r/g, "\r")
          .replace(/\\t/g, "\t")
          .replace(/\\"/g, '"')
          .replace(/\\\\/g, "\\");
      }
    } else {
      const hashIdx = value.indexOf(" #");
      if (hashIdx !== -1) {
        value = value.slice(0, hashIdx).trim();
      }
    }

    targetEnv[key] = value;
    loaded += 1;
  }

  return loaded;
}

export function parseArgs(argv) {
  const opts = {
    suite: "mock",
    scope: "full",
    strict: false,
    baselines: false,
    updateBaselines: false,
    archive: false,
    uploadDrive: false,
    grep: "",
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--suite") {
      const val = argv[++i];
      if (!val || !VALID_SUITES.has(val)) {
        throw new Error(`Invalid --suite value: "${val || ""}". Expected mock|desktop|all.`);
      }
      opts.suite = val;
    } else if (arg === "--scope") {
      const val = argv[++i];
      if (!val || !VALID_SCOPES.has(val)) {
        throw new Error(`Invalid --scope value: "${val || ""}". Expected smoke|golden|full.`);
      }
      opts.scope = val;
    } else if (arg === "--grep") {
      const val = argv[++i];
      if (!val) {
        throw new Error("Missing expression after --grep.");
      }
      opts.grep = val;
    } else if (arg === "--strict") {
      opts.strict = true;
    } else if (arg === "--baselines") {
      opts.baselines = true;
    } else if (arg === "--update-baselines") {
      opts.updateBaselines = true;
    } else if (arg === "--archive") {
      opts.archive = true;
    } else if (arg === "--upload-drive") {
      opts.uploadDrive = true;
      opts.archive = true;
    } else {
      throw new Error(`Unknown argument: "${arg}". Run with --help for usage.`);
    }
  }

  return opts;
}

export function resolveDesktopBinary({
  env = process.env,
  repoRoot = DEFAULT_REPO_ROOT,
  existsSync = fs.existsSync,
} = {}) {
  const candidates = [];
  if (env.DAYNOTE_E2E_BIN) {
    candidates.push(path.resolve(repoRoot, env.DAYNOTE_E2E_BIN));
  }
  candidates.push(
    path.join(repoRoot, "src-tauri", "target", "debug", "daynote-desktop.exe"),
    path.join(repoRoot, "src-tauri", "target", "release", "daynote-desktop.exe"),
    path.join(repoRoot, "target", "debug", "daynote-desktop.exe"),
    path.join(repoRoot, "target", "release", "daynote-desktop.exe")
  );

  const found = candidates.find((candidate) => existsSync(candidate)) || null;
  return { found, candidates };
}

export function resolveGrepForScope(scope, explicitGrep = "") {
  if (explicitGrep) return explicitGrep;
  if (scope === "smoke") return "@smoke";
  if (scope === "golden") return "@smoke|@golden";
  return "";
}

export function buildChildEnv({
  baseEnv = process.env,
  suite = "mock",
  scope = "full",
  strict = false,
  baselines = false,
  updateBaselines = false,
} = {}) {
  const env = { ...baseEnv };
  const isStrict = Boolean(strict || scope === "golden" || scope === "full" || env.E2E_STRICT === "true");
  if (isStrict) {
    env.E2E_STRICT = "true";
  }

  const isCI = env.CI === "true" || env.CI === "1";
  if (updateBaselines) {
    env.UPDATE_BASELINES = "1";
    delete env.E2E_SKIP_BASELINES;
  } else if (baselines || isCI) {
    delete env.E2E_SKIP_BASELINES;
  } else {
    env.E2E_SKIP_BASELINES = "1";
  }

  if (suite === "mock") {
    env.E2E_PARTIAL_NOTE = "PARTIAL (L2 only)";
  } else if (suite === "desktop") {
    env.E2E_PARTIAL_NOTE = "PARTIAL (L3 only)";
  } else {
    delete env.E2E_PARTIAL_NOTE;
  }

  return env;
}

export function validatePreflight({
  suite = "mock",
  scope = "full",
  strict = false,
  env = process.env,
  platform = process.platform,
  repoRoot = DEFAULT_REPO_ROOT,
  existsSync = fs.existsSync,
} = {}) {
  if (!VALID_SUITES.has(suite)) {
    return {
      ok: false,
      error: `Invalid suite "${suite}". Expected mock|desktop|all.`,
      desktopBinary: null,
    };
  }
  if (!VALID_SCOPES.has(scope)) {
    return {
      ok: false,
      error: `Invalid scope "${scope}". Expected smoke|golden|full.`,
      desktopBinary: null,
    };
  }

  const needsDesktop = suite === "desktop" || suite === "all";
  if (needsDesktop && platform !== "win32") {
    return {
      ok: false,
      error: `Suite "${suite}" requires Windows (win32), but current platform is "${platform}". Refusing silent skip. Use "--suite mock" on non-Windows platforms.`,
      desktopBinary: null,
    };
  }

  let desktopBinary = null;
  if (needsDesktop) {
    const resolved = resolveDesktopBinary({ env, repoRoot, existsSync });
    if (!resolved.found) {
      return {
        ok: false,
        error:
          `Cannot find daynote-desktop.exe required for suite "${suite}". Checked:\n` +
          resolved.candidates.map((p) => `  - ${p}`).join("\n") +
          "\nBuild it with: cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol",
        desktopBinary: null,
      };
    }
    desktopBinary = resolved.found;
  }

  const isStrict = Boolean(strict || scope === "golden" || scope === "full" || env.E2E_STRICT === "true");
  if (isStrict && needsDesktop && !String(env.TEST_LAB_SECRET || "").trim()) {
    return {
      ok: false,
      error: `E2E_STRICT is enabled for suite "${suite}" (scope "${scope}"), but TEST_LAB_SECRET is missing. Refusing silent skip.`,
      desktopBinary,
    };
  }

  return { ok: true, error: null, desktopBinary };
}

function printHelp() {
  console.log(`Usage: node e2e/scripts/run-e2e.mjs [options]

Options:
  --suite <mock|desktop|all>   Test suite to run (default: mock)
  --scope <smoke|golden|full>  Tag scope to execute (default: full)
  --grep <expr>                Override Playwright --grep expression
  --strict                     Enable strict mode (E2E_STRICT=true)
  --baselines                  Enable pixel baseline comparisons locally
  --update-baselines           Update visual baseline snapshots
  --archive                    Run archiver after tests complete
  --upload-drive               Archive and upload bundle to Google Drive
  --help, -h                   Show this help message
`);
}

function cleanArtifactsDir(e2eRoot) {
  const artifactsDir = path.join(e2eRoot, "artifacts");
  if (fs.existsSync(artifactsDir)) {
    fs.rmSync(artifactsDir, { recursive: true, force: true });
  }
  const staleMissingBaselines = path.join(e2eRoot, "test-results", "missing-baselines.json");
  if (fs.existsSync(staleMissingBaselines)) {
    fs.rmSync(staleMissingBaselines, { force: true });
  }
}

function runPlaywrightSuite({ suiteName, configFile, grep, updateBaselines, env, e2eRoot }) {
  const cliPath = path.join(e2eRoot, "node_modules", "@playwright", "test", "cli.js");
  const args = [cliPath, "test", "--config", configFile];
  if (grep) {
    args.push("--grep", grep);
  }
  if (updateBaselines && suiteName === "mock") {
    args.push("--update-snapshots");
  }

  console.log(`[run-e2e] Running suite="${suiteName}" via Playwright (${configFile})${grep ? ` grep="${grep}"` : ""}...`);
  const result = spawnSync(process.execPath, args, {
    cwd: e2eRoot,
    env,
    stdio: "inherit",
  });
  return typeof result.status === "number" ? result.status : 1;
}

function runArchiver({ suiteName, uploadDrive, env, e2eRoot }) {
  const archiveScript = path.join(e2eRoot, "archiver", "archive.mjs");
  const args = [archiveScript, "--suite", suiteName];
  if (uploadDrive) {
    args.push("--upload-drive");
  }
  console.log(`[run-e2e] Running archiver for suite="${suiteName}"${uploadDrive ? " (upload-drive)" : ""}...`);
  const result = spawnSync(process.execPath, args, {
    cwd: e2eRoot,
    env,
    stdio: "inherit",
  });
  return typeof result.status === "number" ? result.status : 1;
}

export function main(argv = process.argv.slice(2)) {
  const e2eRoot = DEFAULT_E2E_ROOT;
  const repoRoot = DEFAULT_REPO_ROOT;

  loadEnvFile(path.join(e2eRoot, ".env.local"), process.env);

  let opts;
  try {
    opts = parseArgs(argv);
  } catch (err) {
    console.error(`[run-e2e] ${err.message}`);
    process.exit(1);
  }

  if (opts.help) {
    printHelp();
    process.exit(0);
  }

  const preflight = validatePreflight({
    suite: opts.suite,
    scope: opts.scope,
    strict: opts.strict,
    env: process.env,
    platform: process.platform,
    repoRoot,
  });

  if (!preflight.ok) {
    console.error(`[run-e2e] Preflight failed: ${preflight.error}`);
    process.exit(1);
  }

  cleanArtifactsDir(e2eRoot);

  const grep = resolveGrepForScope(opts.scope, opts.grep);
  const childEnv = buildChildEnv({
    baseEnv: process.env,
    suite: opts.suite,
    scope: opts.scope,
    strict: opts.strict,
    baselines: opts.baselines,
    updateBaselines: opts.updateBaselines,
  });
  if (preflight.desktopBinary && !childEnv.DAYNOTE_E2E_BIN) {
    childEnv.DAYNOTE_E2E_BIN = preflight.desktopBinary;
  }

  const suitesToRun = opts.suite === "all" ? ["mock", "desktop"] : [opts.suite];
  let finalExitCode = 0;

  for (const suiteName of suitesToRun) {
    const configFile =
      suiteName === "mock" ? "playwright.mock.config.ts" : "playwright.desktop.config.ts";
    const status = runPlaywrightSuite({
      suiteName,
      configFile,
      grep,
      updateBaselines: opts.updateBaselines,
      env: childEnv,
      e2eRoot,
    });
    if (status !== 0) {
      finalExitCode = status;
    }

    if (opts.archive) {
      const archiveStatus = runArchiver({
        suiteName,
        uploadDrive: opts.uploadDrive,
        env: childEnv,
        e2eRoot,
      });
      if (archiveStatus !== 0) {
        console.error(`[run-e2e] Archiver exited with code ${archiveStatus} for suite="${suiteName}".`);
        if (finalExitCode === 0 && childEnv.E2E_STRICT === "true") {
          finalExitCode = archiveStatus;
        }
      }
    }
  }

  process.exit(finalExitCode);
}

const isMainModule =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;
if (isMainModule) {
  main();
}
