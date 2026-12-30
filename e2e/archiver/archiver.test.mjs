import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { getDriveAuthConfig, shouldPruneArchiveFolder } from "./gdrive.mjs";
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
    });

    assert.match(md, /## AI Review Protocol/);
    assert.match(md, /abc1234/);
    assert.match(md, /mock\/nine-windows\.spec\.ts:55/);
    assert.match(md, /sticky-note\.png/);
    assert.match(md, /update_baselines=true/);

    const html = buildIndexHtml({
      suiteName: "mock",
      runLabel: "mock-test-run",
      summaryMarkdown: md,
      artifactFiles: { screenshots: ["a.png"], diffs: [], videos: ["c.mp4"], traces: [] },
    });
    assert.match(html, /DayNote E2E Archive/);
    assert.match(html, /screenshots\/a\.png/);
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

  it("builds faststart H.264 ffmpeg transcode arguments", () => {
    const args = buildTranscodeArgs("in.webm", "out.mp4");
    assert.ok(args.includes("libx264"));
    assert.ok(args.includes("+faststart"));
    assert.equal(args[args.length - 1], "out.mp4");
  });
});
