import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export function readGitContext(cwd = process.cwd()) {
  const safeGit = (cmd) => {
    try {
      return execSync(cmd, { cwd, stdio: ["ignore", "pipe", "ignore"] })
        .toString("utf8")
        .trim();
    } catch {
      return "";
    }
  };
  const sha = process.env.GITHUB_SHA || safeGit("git rev-parse --short HEAD") || "unknown";
  const branch =
    process.env.GITHUB_REF_NAME || safeGit("git rev-parse --abbrev-ref HEAD") || "unknown";
  const recentCommits = safeGit("git log -n 5 --oneline")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  return { sha, branch, recentCommits };
}

export function extractTestsFromPlaywrightJson(reportJson) {
  const items = [];
  if (!reportJson || !Array.isArray(reportJson.suites)) return items;

  function walkSuite(suite, parentTitles) {
    const titles = suite.title ? [...parentTitles, suite.title] : parentTitles;
    for (const spec of suite.specs || []) {
      const fullTitle = [...titles, spec.title].filter(Boolean).join(" > ");
      const sourceFile = spec.file || suite.file || "";
      const sourceLine = spec.line || 0;
      const lastTest = (spec.tests || [])[spec.tests.length - 1];
      const lastResult = lastTest?.results?.[lastTest.results.length - 1];
      const status = lastResult?.status || (spec.ok ? "passed" : "failed");
      const errorMessage =
        lastResult?.error?.message ||
        (lastResult?.errors || []).map((e) => e.message).filter(Boolean).join("; ") ||
        "";
      items.push({
        title: fullTitle,
        status,
        durationMs: lastResult?.duration || 0,
        source: sourceLine ? `${sourceFile}:${sourceLine}` : sourceFile,
        error: errorMessage.split("\n")[0].slice(0, 240),
        attachments: (lastResult?.attachments || []).map((a) => ({
          name: a.name,
          path: a.path,
          contentType: a.contentType,
        })),
      });
    }
    for (const child of suite.suites || []) {
      walkSuite(child, titles);
    }
  }

  for (const suite of reportJson.suites) {
    walkSuite(suite, []);
  }
  return items;
}

export function buildSummaryMarkdown({
  suiteName,
  runLabel,
  gitContext,
  tests,
  missingBaselines = [],
  driveBasePath = "",
  artifactFiles = { screenshots: [], diffs: [], videos: [], traces: [] },
  partialNote = "",
  strict = false,
}) {
  const passed = tests.filter((t) => t.status === "passed").length;
  const failed = tests.filter((t) => t.status === "failed" || t.status === "timedOut" || t.status === "interrupted").length;
  const skipped = tests.filter((t) => t.status === "skipped").length;
  const executedCount = passed + failed;
  const failedOrDiffed = tests.filter(
    (t) => t.status === "failed" || t.status === "timedOut" || t.status === "interrupted"
  );

  const lines = [
    `# DayNote E2E Summary — ${suiteName}`,
    "",
    ...(partialNote ? [`> **Coverage**: \`${partialNote}\``, ""] : []),
    ...(executedCount === 0
      ? [
          `> **Status**: **FAIL — 0 executed tests${strict ? " (E2E_STRICT=true)" : ""}**`,
          "",
        ]
      : strict && skipped > 0
        ? [
            `> **Status**: **FAIL — ${skipped} skipped test(s) under E2E_STRICT=true**`,
            "",
          ]
        : []),
    "## AI Review Protocol",
    "- Read this `SUMMARY.md` first before inspecting binary artifacts.",
    "- Check the Failed / Visual Diff / Missing Baseline tables below for exact source lines and relative artifact paths.",
    "- Inspect `diffs/` PNGs for visual regressions, `videos/*.mp4` for interaction flows, and `traces/` for Playwright trace replay.",
    "- Never assume missing baselines are regressions until the initial Linux `update_baselines=true` approval PR has landed.",
    "",
    "## Run Metadata",
    `- **Run**: \`${runLabel}\``,
    `- **Branch**: \`${gitContext.branch}\``,
    `- **Commit**: \`${gitContext.sha}\``,
    ...(partialNote ? [`- **Coverage**: \`${partialNote}\``] : []),
    `- **Totals**: ${tests.length} total | ${executedCount} executed | ${passed} passed | ${failed} failed | ${skipped} skipped`,
    `- **Artifacts**: ${artifactFiles.screenshots.length} screenshots, ${artifactFiles.diffs.length} diffs, ${artifactFiles.videos.length} videos, ${artifactFiles.traces.length} traces`,
    ...(driveBasePath ? [`- **Drive Path**: \`${driveBasePath}\``] : []),
    "",
    "## Recent Commits (`git log -n 5`)",
    ...(gitContext.recentCommits.length > 0
      ? gitContext.recentCommits.map((c) => `- \`${c}\``)
      : ["- _(git history unavailable)_"]),
    "",
    "## Failed / Diffed Cases",
  ];

  if (failedOrDiffed.length === 0) {
    lines.push("All executed tests passed with zero failures or visual diffs.");
  } else {
    lines.push("| Test | Status | Source | Artifact / Drive Path | Error |");
    lines.push("| --- | --- | --- | --- | --- |");
    for (const item of failedOrDiffed) {
      const relArtifact = item.attachments[0]?.name
        ? driveBasePath
          ? `${driveBasePath}/${item.attachments[0].name}`
          : item.attachments[0].name
        : "-";
      const safeErr = (item.error || "-").replace(/\|/g, "\\|");
      lines.push(
        `| ${item.title.replace(/\|/g, "\\|")} | ${item.status} | \`${item.source || "-"}\` | \`${relArtifact}\` | ${safeErr} |`
      );
    }
  }

  lines.push("", "## Visual Baselines Status");
  if (missingBaselines.length === 0) {
    lines.push("All checked visual baselines are present or up to date.");
  } else {
    lines.push(
      "The following platform-locked baselines have not been committed yet (run workflow with `update_baselines=true` on Linux to seed them):"
    );
    lines.push("");
    lines.push("| Snapshot | Platform | Expected Path | Test |");
    lines.push("| --- | --- | --- | --- |");
    for (const entry of missingBaselines) {
      lines.push(
        `| \`${entry.snapshotName}\` | \`${entry.platform}\` | \`${entry.expectedPath}\` | ${entry.testTitle.replace(/\|/g, "\\|")} |`
      );
    }
  }

  lines.push("");
  return lines.join("\n");
}

export function buildIndexHtml({ suiteName, runLabel, summaryMarkdown, artifactFiles }) {
  const esc = (s) =>
    String(s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");

  const renderLinks = (title, dir, files) => {
    if (!files.length) return `<section><h2>${esc(title)}</h2><p>None</p></section>`;
    const items = files
      .map((f) => `<li><a href="${esc(`${dir}/${path.basename(f)}`)}">${esc(path.basename(f))}</a></li>`)
      .join("\n");
    return `<section><h2>${esc(title)} (${files.length})</h2><ul>${items}</ul></section>`;
  };

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>DayNote E2E — ${esc(suiteName)} (${esc(runLabel)})</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; max-width: 960px; margin: 24px auto; padding: 0 16px; color: #23201a; background: #fcfbf6; }
    pre { background: #f4efe0; padding: 14px; border-radius: 8px; overflow-x: auto; white-space: pre-wrap; }
    ul { line-height: 1.7; }
  </style>
</head>
<body>
  <h1>DayNote E2E Archive — ${esc(suiteName)}</h1>
  <p>Run: <code>${esc(runLabel)}</code> | <a href="SUMMARY.md">SUMMARY.md</a> | <a href="report.json">report.json</a></p>
  <pre>${esc(summaryMarkdown)}</pre>
  ${renderLinks("Screenshots", "screenshots", artifactFiles.screenshots)}
  ${renderLinks("Visual Diffs", "diffs", artifactFiles.diffs)}
  ${renderLinks("Videos", "videos", artifactFiles.videos)}
  ${renderLinks("Traces", "traces", artifactFiles.traces)}
</body>
</html>
`;
}

export function writeSummaryBundle(outDir, summaryMarkdown, reportPayload, indexHtml) {
  fs.mkdirSync(outDir, { recursive: true });
  fs.writeFileSync(path.join(outDir, "SUMMARY.md"), summaryMarkdown, "utf8");
  fs.writeFileSync(path.join(outDir, "report.json"), `${JSON.stringify(reportPayload, null, 2)}\n`, "utf8");
  fs.writeFileSync(path.join(outDir, "index.html"), indexHtml, "utf8");
}
