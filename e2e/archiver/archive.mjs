import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { getDriveAuthConfig, uploadBundleToDrive } from "./gdrive.mjs";
import { sendArchiveNotification } from "./notify.mjs";
import {
  buildIndexHtml,
  buildSummaryMarkdown,
  extractTestsFromPlaywrightJson,
  readGitContext,
  writeSummaryBundle,
} from "./summary.mjs";
import { transcodeVideosToDir } from "./transcode.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const e2eRoot = path.resolve(__dirname, "..");

function parseArgs(argv) {
  const opts = {
    suite: "mock",
    reportPath: "",
    resultsDir: "",
    outputDir: "",
    uploadDrive: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--suite" && argv[i + 1]) opts.suite = argv[++i];
    else if (arg === "--report" && argv[i + 1]) opts.reportPath = argv[++i];
    else if (arg === "--results-dir" && argv[i + 1]) opts.resultsDir = argv[++i];
    else if (arg === "--output-dir" && argv[i + 1]) opts.outputDir = argv[++i];
    else if (arg === "--upload-drive") opts.uploadDrive = true;
  }
  return opts;
}

function copyMatchingFiles(srcDir, destDir, predicate) {
  fs.mkdirSync(destDir, { recursive: true });
  const copied = [];
  if (!srcDir || !fs.existsSync(srcDir)) return copied;

  let idx = 0;
  function walk(dir) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (predicate(entry.name, full)) {
        idx += 1;
        const safeName = `${String(idx).padStart(2, "0")}-${entry.name}`;
        const out = path.join(destDir, safeName);
        fs.copyFileSync(full, out);
        copied.push(out);
      }
    }
  }
  walk(srcDir);
  return copied;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const timestamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const runLabel = process.env.E2E_RUN_LABEL || `${opts.suite}-${timestamp}`;

  const reportPath = opts.reportPath
    ? path.resolve(opts.reportPath)
    : path.join(e2eRoot, "test-results", `${opts.suite}-report.json`);
  const resultsDir = opts.resultsDir
    ? path.resolve(opts.resultsDir)
    : path.join(e2eRoot, "test-results", opts.suite);
  const outDir = opts.outputDir
    ? path.resolve(opts.outputDir)
    : path.join(e2eRoot, "artifacts", runLabel);

  fs.mkdirSync(outDir, { recursive: true });

  let reportJson = {};
  if (fs.existsSync(reportPath)) {
    reportJson = JSON.parse(fs.readFileSync(reportPath, "utf8"));
  }
  const tests = extractTestsFromPlaywrightJson(reportJson);

  const missingBaselinesPath = path.join(e2eRoot, "test-results", "missing-baselines.json");
  let missingBaselines = [];
  if (fs.existsSync(missingBaselinesPath)) {
    try {
      missingBaselines = JSON.parse(fs.readFileSync(missingBaselinesPath, "utf8"));
    } catch {
      missingBaselines = [];
    }
  }

  const screenshots = copyMatchingFiles(
    resultsDir,
    path.join(outDir, "screenshots"),
    (name) => /\.png$/i.test(name) && !/-diff\.png$/i.test(name)
  );
  const diffs = copyMatchingFiles(
    resultsDir,
    path.join(outDir, "diffs"),
    (name) => /-diff\.png$/i.test(name)
  );
  const traces = copyMatchingFiles(
    resultsDir,
    path.join(outDir, "traces"),
    (name) => /trace.*\.zip$/i.test(name) || /\.zip$/i.test(name)
  );
  const transcoded = transcodeVideosToDir([resultsDir], path.join(outDir, "videos"));
  const videos = transcoded.map((v) => v.output);

  const artifactFiles = { screenshots, diffs, videos, traces };
  const gitContext = readGitContext(path.resolve(e2eRoot, ".."));

  const partialNote = process.env.E2E_PARTIAL_NOTE || "";
  const strict = process.env.E2E_STRICT === "true";

  let driveBasePath = opts.uploadDrive && getDriveAuthConfig() ? `${opts.suite}/${runLabel}` : "";
  const summaryMdInitial = buildSummaryMarkdown({
    suiteName: opts.suite,
    runLabel,
    gitContext,
    tests,
    missingBaselines,
    driveBasePath,
    artifactFiles,
    partialNote,
    strict,
  });
  const indexHtml = buildIndexHtml({
    suiteName: opts.suite,
    runLabel,
    summaryMarkdown: summaryMdInitial,
    artifactFiles,
  });

  writeSummaryBundle(
    outDir,
    summaryMdInitial,
    {
      suite: opts.suite,
      runLabel,
      partialNote,
      strict,
      git: gitContext,
      tests,
      missingBaselines,
      artifacts: artifactFiles,
    },
    indexHtml
  );

  if (opts.uploadDrive) {
    try {
      const uploadResult = await uploadBundleToDrive({
        localBundleDir: outDir,
        suiteName: opts.suite,
        runLabel,
      });
      if (uploadResult.skipped) {
        console.warn(`[archiver] Google Drive upload skipped: ${uploadResult.reason}`);
      } else {
        driveBasePath = uploadResult.drivePath;
        console.log(
          `[archiver] Uploaded ${uploadResult.uploadedFiles} files to Drive (${driveBasePath}); pruned ${uploadResult.prunedFolders} expired folders.`
        );
      }
    } catch (err) {
      console.warn(`[archiver] Google Drive upload failed (non-fatal): ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  const passed = tests.filter((t) => t.status === "passed").length;
  const failed = tests.filter((t) => t.status === "failed" || t.status === "timedOut" || t.status === "interrupted").length;
  const skipped = tests.filter((t) => t.status === "skipped").length;
  const executedCount = passed + failed;

  await sendArchiveNotification({
    suiteName: opts.suite,
    runLabel,
    passed,
    failed,
    skipped,
    drivePath: driveBasePath,
  });

  if (strict && executedCount === 0) {
    console.error(
      `[archiver] ERROR: E2E_STRICT=true and executedCount === 0 for suite "${opts.suite}". Refusing empty/skipped pass.`
    );
    process.exitCode = 1;
  } else if (strict && skipped > 0) {
    console.error(
      `[archiver] ERROR: E2E_STRICT=true and ${skipped} test(s) were skipped for suite "${opts.suite}". Refusing partial skipped pass.`
    );
    process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error("[archiver] Fatal error:", err);
  process.exit(1);
});
