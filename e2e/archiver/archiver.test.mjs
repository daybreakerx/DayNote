import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import {
  buildChildEnv,
  loadEnvFile,
  parseArgs,
  resolveGrepForScope,
  validatePreflight,
} from "../scripts/run-e2e.mjs";
import {
  getDriveAuthConfig,
  parseWindowsProxyServer,
  resolveProxyUrl,
  shouldPruneArchiveFolder,
} from "./gdrive.mjs";
import {
  buildIndexHtml,
  buildSummaryMarkdown,
  extractTestsFromPlaywrightJson,
} from "./summary.mjs";
import { buildTranscodeArgs } from "./transcode.mjs";

describe("e2e archiver", () => {
  it("extracts test outcomes and renders SUMMARY.md with AI Review Protocol and missing baselines", () => {
    const sampleReport = {
      suites: [
        {
          title: "L2 9-Window Desktop UI Mock E2E",
          file: "mock/nine-windows.spec.ts",
          specs: [
            {
              title: "1. StickyNoteWindow",
              file: "mock/nine-windows.spec.ts",
              line: 10,
              ok: true,
              tests: [{ results: [{ status: "passed", duration: 420, attachments: [] }] }],
            },
            {
              title: "2. SettingsWindow",
              file: "mock/nine-windows.spec.ts",
              line: 55,
              ok: false,
              tests: [
                {
                  results: [
                    {
                      status: "failed",
                      duration: 810,
                      error: { message: "Expected zero console errors" },
                      attachments: [{ name: "settings-diff.png", path: "/tmp/settings-diff.png" }],
                    },
                  ],
                },
              ],
            },
          ],
        },
      ],
    };

    const tests = extractTestsFromPlaywrightJson(sampleReport);
    assert.equal(tests.length, 2);
    assert.equal(tests[1].source, "mock/nine-windows.spec.ts:55");

    const md = buildSummaryMarkdown({
      suiteName: "mock",
      runLabel: "mock-test-run",
      gitContext: {
        sha: "abc1234",
        branch: "feat/playwright-desktop-e2e",
        recentCommits: ["abc1234 feat: add e2e"],
      },
      tests,
      missingBaselines: [
        {
          snapshotName: "sticky-note.png",
          platform: "linux",
          expectedPath: "mock/__snapshots__/nine-windows.spec.ts/sticky-note-linux.png",
          testTitle: "1. StickyNoteWindow",
        },
      ],
      driveBasePath: "mock/mock-test-run",
      artifactFiles: { screenshots: ["a.png"], diffs: ["b-diff.png"], videos: ["c.mp4"], traces: [] },
      partialNote: "PARTIAL (L2 only)",
    });

    assert.match(md, /## AI Review Protocol/);
    assert.match(md, /abc1234/);
    assert.match(md, /mock\/nine-windows\.spec\.ts:55/);
    assert.match(md, /sticky-note\.png/);
    assert.match(md, /update_baselines=true/);
    assert.match(md, /PARTIAL \(L2 only\)/);
    assert.match(md, /2 executed/);

    const html = buildIndexHtml({
      suiteName: "mock",
      runLabel: "mock-test-run",
      summaryMarkdown: md,
      artifactFiles: { screenshots: ["a.png"], diffs: [], videos: ["c.mp4"], traces: [] },
    });
    assert.match(html, /DayNote E2E Archive/);
    assert.match(html, /screenshots\/a\.png/);
  });

  it("flags zero executed tests prominently in SUMMARY.md", () => {
    const md = buildSummaryMarkdown({
      suiteName: "desktop",
      runLabel: "desktop-empty",
      gitContext: { sha: "deadbee", branch: "main", recentCommits: [] },
      tests: [{ title: "skipped case", status: "skipped", durationMs: 0, source: "a.spec.ts:1", error: "", attachments: [] }],
      strict: true,
    });
    assert.match(md, /FAIL — 0 executed tests/);
    assert.match(md, /E2E_STRICT=true/);
    assert.match(md, /0 executed/);
  });

  it("flags unexpected skipped tests prominently in SUMMARY.md under strict mode", () => {
    const md = buildSummaryMarkdown({
      suiteName: "desktop",
      runLabel: "desktop-partial-skip",
      gitContext: { sha: "deadbee", branch: "main", recentCommits: [] },
      tests: [
        { title: "passed case", status: "passed", durationMs: 100, source: "a.spec.ts:1", error: "", attachments: [] },
        { title: "skipped case", status: "skipped", durationMs: 0, source: "b.spec.ts:1", error: "", attachments: [] },
      ],
      strict: true,
    });
    assert.match(md, /FAIL — 1 skipped test\(s\) under E2E_STRICT=true/);
    assert.match(md, /1 skipped/);
  });

  it("enforces 90-day Drive retention while skipping release-gate and v* folders", () => {
    const now = Date.parse("2026-12-30T00:00:00Z");
    const oldDate = "2026-08-01T00:00:00Z";
    const freshDate = "2026-12-15T00:00:00Z";

    assert.equal(shouldPruneArchiveFolder("mock-2026-08-01", oldDate, now, 90), true);
    assert.equal(shouldPruneArchiveFolder("mock-2026-12-15", freshDate, now, 90), false);
    assert.equal(shouldPruneArchiveFolder("release-gate-2026-08-01", oldDate, now, 90), false);
    assert.equal(shouldPruneArchiveFolder("v0.2.5", oldDate, now, 90), false);
  });

  it("returns null Drive auth config when secrets are absent", () => {
    assert.equal(getDriveAuthConfig({}), null);
  });

  it("parses Windows multi-protocol ProxyServer registry strings", () => {
    assert.equal(
      parseWindowsProxyServer("http=127.0.0.1:7890;https=127.0.0.1:7891;ftp=127.0.0.1:7892"),
      "http://127.0.0.1:7891"
    );
    assert.equal(
      parseWindowsProxyServer("http=127.0.0.1:7890;ftp=127.0.0.1:7892"),
      "http://127.0.0.1:7890"
    );
    assert.equal(parseWindowsProxyServer("127.0.0.1:10809"), "http://127.0.0.1:10809");
    assert.equal(parseWindowsProxyServer("https://proxy.example.com:8443"), "https://proxy.example.com:8443");
    assert.equal(parseWindowsProxyServer("ftp=127.0.0.1:2121"), null);
    assert.equal(parseWindowsProxyServer(""), null);
  });

  it("resolves proxy URLs case-insensitively with HTTPS priority", () => {
    assert.equal(resolveProxyUrl({ https_proxy: "http://127.0.0.1:7890" }), "http://127.0.0.1:7890");
    assert.equal(
      resolveProxyUrl({
        HTTP_PROXY: "http://127.0.0.1:1111",
        https_proxy: "http://127.0.0.1:2222",
      }),
      "http://127.0.0.1:2222"
    );
    assert.equal(resolveProxyUrl({ http_proxy: "127.0.0.1:3333" }), "http://127.0.0.1:3333");
    assert.equal(resolveProxyUrl({}), null);
  });

  it("builds faststart H.264 ffmpeg transcode arguments", () => {
    const args = buildTranscodeArgs("in.webm", "out.mp4");
    assert.ok(args.includes("libx264"));
    assert.ok(args.includes("+faststart"));
    assert.equal(args[args.length - 1], "out.mp4");
  });
});

describe("run-e2e launcher", () => {
  it("parses CLI options and maps scopes to grep patterns", () => {
    const opts = parseArgs(["--suite", "mock", "--scope", "golden", "--archive", "--upload-drive"]);
    assert.equal(opts.suite, "mock");
    assert.equal(opts.scope, "golden");
    assert.equal(opts.archive, true);
    assert.equal(opts.uploadDrive, true);

    assert.equal(resolveGrepForScope("smoke"), "@smoke");
    assert.equal(resolveGrepForScope("golden"), "@smoke|@golden");
    assert.equal(resolveGrepForScope("full"), "");
    assert.equal(resolveGrepForScope("golden", "@custom"), "@custom");
  });

  it("loads .env.local without overwriting existing environment variables", () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "daynote-env-test-"));
    const envFile = path.join(tmpDir, ".env.local");
    fs.writeFileSync(
      envFile,
      [
        "# comment line",
        "",
        "EXISTING_KEY=from_file",
        'QUOTED_DOUBLE="hello world"',
        "QUOTED_SINGLE='single value'",
        "export EXPORTED_KEY=abc123",
      ].join("\n"),
      "utf8"
    );
    const target = { EXISTING_KEY: "from_env" };
    const loaded = loadEnvFile(envFile, target);
    fs.rmSync(tmpDir, { recursive: true, force: true });

    assert.equal(loaded, 3);
    assert.equal(target.EXISTING_KEY, "from_env");
    assert.equal(target.QUOTED_DOUBLE, "hello world");
    assert.equal(target.QUOTED_SINGLE, "single value");
    assert.equal(target.EXPORTED_KEY, "abc123");
  });

  it("rejects desktop and all suites on non-Windows platforms", () => {
    const desktopRes = validatePreflight({ suite: "desktop", platform: "linux", env: {} });
    assert.equal(desktopRes.ok, false);
    assert.match(desktopRes.error, /Windows/i);

    const allRes = validatePreflight({ suite: "all", platform: "darwin", env: {} });
    assert.equal(allRes.ok, false);
    assert.match(allRes.error, /Windows/i);

    const mockRes = validatePreflight({ suite: "mock", platform: "linux", env: {} });
    assert.equal(mockRes.ok, true);
  });

  it("rejects desktop suite when daynote-desktop.exe is missing", () => {
    const res = validatePreflight({
      suite: "desktop",
      scope: "smoke",
      platform: "win32",
      env: {},
      existsSync: () => false,
    });
    assert.equal(res.ok, false);
    assert.match(res.error, /daynote-desktop\.exe/);
  });

  it("rejects desktop suite in strict mode when TEST_LAB_SECRET is missing", () => {
    const res = validatePreflight({
      suite: "desktop",
      scope: "golden",
      platform: "win32",
      env: {},
      existsSync: (p) => String(p).endsWith("daynote-desktop.exe"),
    });
    assert.equal(res.ok, false);
    assert.match(res.error, /TEST_LAB_SECRET/);

    const whitespaceRes = validatePreflight({
      suite: "desktop",
      scope: "golden",
      platform: "win32",
      env: { TEST_LAB_SECRET: "   " },
      existsSync: (p) => String(p).endsWith("daynote-desktop.exe"),
    });
    assert.equal(whitespaceRes.ok, false);
    assert.match(whitespaceRes.error, /TEST_LAB_SECRET/);
  });

  it("sets E2E_SKIP_BASELINES, E2E_STRICT, and E2E_PARTIAL_NOTE accurately", () => {
    const localMock = buildChildEnv({ baseEnv: {}, suite: "mock", scope: "full" });
    assert.equal(localMock.E2E_SKIP_BASELINES, "1");
    assert.equal(localMock.E2E_STRICT, "true");
    assert.equal(localMock.E2E_PARTIAL_NOTE, "PARTIAL (L2 only)");

    const ciMock = buildChildEnv({ baseEnv: { CI: "true" }, suite: "mock", scope: "golden" });
    assert.equal(ciMock.E2E_SKIP_BASELINES, undefined);
    assert.equal(ciMock.E2E_STRICT, "true");

    const updateMock = buildChildEnv({ baseEnv: {}, suite: "mock", scope: "full", updateBaselines: true });
    assert.equal(updateMock.E2E_SKIP_BASELINES, undefined);
    assert.equal(updateMock.UPDATE_BASELINES, "1");

    const allEnv = buildChildEnv({ baseEnv: {}, suite: "all", scope: "smoke" });
    assert.equal(allEnv.E2E_PARTIAL_NOTE, undefined);
  });
});
