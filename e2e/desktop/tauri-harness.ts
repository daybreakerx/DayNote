import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type Browser, type Page } from "@playwright/test";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, "..", "..");

const EXCLUDED_PREWARMED_VIEWS = new Set([
  "tray",
  "tray-menu",
  "tray-preview",
  "note-popup",
]);

const MAX_CAPTURED_LOG_CHARS = 8_192;

export interface LaunchDayNoteOptions {
  stagingCnOrigin?: string;
  extraEnv?: Record<string, string>;
  profileDir?: string;
  notesDir?: string;
  skipLogoutOnTeardown?: boolean;
  preserveDirsOnTeardown?: boolean;
}

export interface DayNoteSession {
  browser: Browser;
  child: ChildProcess;
  tempRoot: string;
  profileDir: string;
  notesDir: string;
  authUrlFile: string;
  cdpPort: number;
  findWindow: (expectedView?: string | null, timeoutMs?: number) => Promise<Page>;
  teardown: () => Promise<void>;
}

interface ChildDiagnostics {
  hasExited: () => boolean;
  formatSummary: () => string;
}

function appendBounded(current: string, chunk: string): string {
  const combined = current + chunk;
  if (combined.length <= MAX_CAPTURED_LOG_CHARS) {
    return combined;
  }
  return combined.slice(combined.length - MAX_CAPTURED_LOG_CHARS);
}

function attachChildDiagnostics(child: ChildProcess): ChildDiagnostics {
  let stdout = "";
  let stderr = "";
  let exited = false;
  let exitCode: number | null = null;
  let exitSignal: NodeJS.Signals | null = null;
  let spawnError: string | null = null;

  child.stdout?.on("data", (buf: Buffer | string) => {
    stdout = appendBounded(stdout, String(buf));
  });
  child.stderr?.on("data", (buf: Buffer | string) => {
    stderr = appendBounded(stderr, String(buf));
  });
  child.once("exit", (code, signal) => {
    exited = true;
    exitCode = code;
    exitSignal = signal;
  });
  child.once("error", (err) => {
    exited = true;
    spawnError = err instanceof Error ? err.message : String(err);
  });

  return {
    hasExited: () => exited || child.exitCode !== null,
    formatSummary: () => {
      const status = exited
        ? `exited (code=${String(exitCode)}, signal=${String(exitSignal)}${spawnError ? `, spawnError=${spawnError}` : ""})`
        : `running (pid=${String(child.pid)})`;
      const parts = [`process=${status}`];
      const trimmedOut = stdout.trim();
      const trimmedErr = stderr.trim();
      if (trimmedOut) {
        parts.push(`stdout:\n${trimmedOut}`);
      }
      if (trimmedErr) {
        parts.push(`stderr:\n${trimmedErr}`);
      }
      return parts.join("\n");
    },
  };
}

export function isDesktopStrictMode(env: NodeJS.ProcessEnv = process.env): boolean {
  return env.E2E_STRICT === "true" || env.E2E_STRICT === "1";
}

export function resolveDayNoteDebugBinary(): string {
  if (process.env.DAYNOTE_E2E_BIN) {
    return path.resolve(process.env.DAYNOTE_E2E_BIN);
  }
  const binaryName = process.platform === "win32" ? "daynote-desktop.exe" : "daynote-desktop";
  const workspaceTarget = path.join(repoRoot, "target", "debug", binaryName);
  const crateTarget = path.join(repoRoot, "src-tauri", "target", "debug", binaryName);
  if (fs.existsSync(workspaceTarget)) {
    return workspaceTarget;
  }
  if (fs.existsSync(crateTarget)) {
    return crateTarget;
  }
  return workspaceTarget;
}

/**
 * Ensures `daynote-desktop.exe` (or `DAYNOTE_E2E_BIN`) exists before running L3 tests.
 * In strict mode (`E2E_STRICT=true`), throws immediately to prevent silent skips.
 */
export function ensureDesktopBinaryOrSkip(
  skipFn: (condition: boolean, description: string) => void,
  env: NodeJS.ProcessEnv = process.env
): string {
  const binaryPath = resolveDayNoteDebugBinary();
  if (!fs.existsSync(binaryPath)) {
    const message = `DayNote Debug binary missing at ${binaryPath}. Build it with "cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol" or set DAYNOTE_E2E_BIN.`;
    if (isDesktopStrictMode(env)) {
      throw new Error(`[E2E_STRICT] ${message}`);
    }
    skipFn(true, message);
  }
  return binaryPath;
}

async function pickFreePort(): Promise<number> {
  return await new Promise<number>((resolve, reject) => {
    const server = net.createServer();
    server.unref();
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      if (!addr || typeof addr === "string") {
        server.close(() => reject(new Error("Failed to allocate free loopback port")));
        return;
      }
      const { port } = addr;
      server.close(() => resolve(port));
    });
  });
}

async function connectOverCdpWithRetry(
  port: number,
  childDiag: ChildDiagnostics,
  timeoutMs = 45_000
): Promise<Browser> {
  const endpoint = `http://127.0.0.1:${port}`;
  const deadline = Date.now() + timeoutMs;
  let lastError: unknown;

  while (Date.now() < deadline) {
    if (childDiag.hasExited()) {
      throw new Error(
        `DayNote process exited before WebView2 CDP became ready at ${endpoint}.\n${childDiag.formatSummary()}`
      );
    }
    try {
      return await chromium.connectOverCDP(endpoint);
    } catch (err) {
      lastError = err;
      await new Promise((r) => setTimeout(r, 350));
    }
  }
  throw new Error(
    `Timed out connecting to DayNote WebView2 CDP at ${endpoint} after ${timeoutMs}ms: ${String(lastError)}\n${childDiag.formatSummary()}`
  );
}

async function terminateChildProcess(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null || child.killed) {
    return;
  }
  child.kill("SIGTERM");
  const exited = await new Promise<boolean>((resolve) => {
    const timer = setTimeout(() => resolve(false), 5_000);
    child.once("exit", () => {
      clearTimeout(timer);
      resolve(true);
    });
  });
  if (!exited && child.exitCode === null) {
    child.kill("SIGKILL");
    await new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, 2_000);
      child.once("exit", () => {
        clearTimeout(timer);
        resolve();
      });
    });
  }
}

async function removeDirWithRetry(targetDir: string, attempts = 4, delayMs = 250): Promise<void> {
  for (let i = 0; i < attempts; i += 1) {
    try {
      fs.rmSync(targetDir, { recursive: true, force: true });
      return;
    } catch {
      if (i + 1 < attempts) {
        await new Promise((r) => setTimeout(r, delayMs));
      }
    }
  }
}

/**
 * Selects a real DayNote app window from CDP contexts while explicitly excluding
 * prewarmed hidden utility windows (`view=tray-menu`, `view=tray`, `view=tray-preview`, `view=note-popup`).
 */
export function selectTargetPage(pages: Page[], expectedView?: string | null): Page | null {
  for (const page of pages) {
    const rawUrl = page.url();
    if (!rawUrl || rawUrl === "about:blank") continue;
    let parsed: URL;
    try {
      parsed = new URL(rawUrl);
    } catch {
      continue;
    }
    const view = parsed.searchParams.get("view");
    if (expectedView) {
      if (view === expectedView) return page;
      continue;
    }
    if (!view || !EXCLUDED_PREWARMED_VIEWS.has(view)) {
      if (!view) return page;
    }
  }
  return null;
}

export async function launchIsolatedDayNote(
  options: LaunchDayNoteOptions = {}
): Promise<DayNoteSession> {
  const binaryPath = resolveDayNoteDebugBinary();
  if (!fs.existsSync(binaryPath)) {
    throw new Error(
      `DayNote Debug binary not found at ${binaryPath}. Run "cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol" or set DAYNOTE_E2E_BIN.`
    );
  }

  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "daynote-e2e-"));
  const profileDir = options.profileDir ? path.resolve(options.profileDir) : path.join(tempRoot, "profile");
  const notesDir = options.notesDir ? path.resolve(options.notesDir) : path.join(tempRoot, "notes");
  const tempRootOwnsPersistedDir = !options.profileDir || !options.notesDir;
  const authUrlFile = path.join(tempRoot, "auth-url.txt");
  fs.mkdirSync(profileDir, { recursive: true });
  fs.mkdirSync(notesDir, { recursive: true });

  // Pre-seed settings.json only if not already present (preserves existing profile on restart tests).
  const settingsPath = path.join(profileDir, "settings.json");
  if (!fs.existsSync(settingsPath)) {
    fs.writeFileSync(
      settingsPath,
      `${JSON.stringify({ onboardingAccountShown: true, autoCheckUpdates: false }, null, 2)}\n`,
      "utf8"
    );
  }

  const cdpPort = await pickFreePort();
  const stagingCnOrigin =
    options.stagingCnOrigin ||
    process.env.DAYNOTE_CLOUD_CN_URL ||
    "https://note-test.daybreaker.cn";

  const env: NodeJS.ProcessEnv = {
    ...process.env,
    DAYNOTE_PROFILE_DIR: profileDir,
    DAYNOTE_DIR: notesDir,
    DAYNOTE_ALLOW_CLOUD_OVERRIDE: "1",
    DAYNOTE_CLOUD_URL: stagingCnOrigin,
    DAYNOTE_CLOUD_CN_URL: stagingCnOrigin,
    DAYNOTE_CLOUD_GLOBAL_URL: stagingCnOrigin,
    DAYNOTE_E2E_AUTH_URL_FILE: authUrlFile,
    DAYNOTE_E2E_CDP_PORT: String(cdpPort),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort}`,
    ...options.extraEnv,
  };

  const child = spawn(binaryPath, [], {
    env,
    stdio: "pipe",
    windowsHide: false,
  });
  const childDiag = attachChildDiagnostics(child);

  let browser: Browser;
  try {
    browser = await connectOverCdpWithRetry(cdpPort, childDiag, 45_000);
  } catch (err) {
    await terminateChildProcess(child);
    if (!(options.preserveDirsOnTeardown && tempRootOwnsPersistedDir)) {
      await removeDirWithRetry(tempRoot);
    }
    throw err;
  }

  const findWindow = async (expectedView: string | null = null, timeoutMs = 20_000): Promise<Page> => {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const allPages = browser.contexts().flatMap((ctx) => ctx.pages());
      const matched = selectTargetPage(allPages, expectedView);
      if (matched) return matched;
      await new Promise((r) => setTimeout(r, 250));
    }
    const urls = browser
      .contexts()
      .flatMap((ctx) => ctx.pages())
      .map((p) => p.url());
    throw new Error(
      `Could not locate DayNote window (expectedView=${String(expectedView)}). Open targets: ${JSON.stringify(urls)}\n${childDiag.formatSummary()}`
    );
  };

  const teardown = async () => {
    // 1. Best-effort cloud logout via Tauri IPC so Windows Keyring entry is wiped cleanly.
    if (!options.skipLogoutOnTeardown) {
      try {
        const allPages = browser.contexts().flatMap((ctx) => ctx.pages());
        const page = selectTargetPage(allPages, null) || allPages[0];
        if (page) {
          await page.evaluate(async () => {
            const internals = (window as unknown as {
              __TAURI_INTERNALS__?: { invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
            }).__TAURI_INTERNALS__;
            if (internals?.invoke) {
              await internals.invoke("logout_cloud").catch(() => {});
            }
          });
        }
      } catch {
        // Ignore if already signed out or window already closed.
      }
    }

    // 2. Close Playwright CDP connection.
    try {
      await browser.close();
    } catch {
      // Ignore close errors.
    }

    // 3. Terminate child process cleanly; force-kill after 5s if still alive.
    await terminateChildProcess(child);

    // 4. Delete isolated temp root unless preserveDirsOnTeardown is protecting a directory inside tempRoot.
    if (!(options.preserveDirsOnTeardown && tempRootOwnsPersistedDir)) {
      await removeDirWithRetry(tempRoot);
    }
  };

  return {
    browser,
    child,
    tempRoot,
    profileDir,
    notesDir,
    authUrlFile,
    cdpPort,
    findWindow,
    teardown,
  };
}
