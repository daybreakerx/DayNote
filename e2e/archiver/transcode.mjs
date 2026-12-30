import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export function isFfmpegInstalled() {
  const res = spawnSync("ffmpeg", ["-version"], { stdio: "ignore" });
  return res.status === 0;
}

export function buildTranscodeArgs(inputPath, outputPath) {
  return [
    "-y",
    "-i",
    inputPath,
    "-c:v",
    "libx264",
    "-pix_fmt",
    "yuv420p",
    "-crf",
    "28",
    "-preset",
    "veryfast",
    "-movflags",
    "+faststart",
    "-an",
    outputPath,
  ];
}

export function collectVideoFiles(rootDir) {
  const results = [];
  if (!rootDir || !fs.existsSync(rootDir)) return results;

  function walk(dir) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (/\.(webm|mp4)$/i.test(entry.name)) {
        results.push(full);
      }
    }
  }
  walk(rootDir);
  return results;
}

export function transcodeVideosToDir(sourceDirs, destVideosDir) {
  fs.mkdirSync(destVideosDir, { recursive: true });
  const hasFfmpeg = isFfmpegInstalled();
  const outputs = [];
  let index = 0;

  for (const srcDir of sourceDirs) {
    for (const filePath of collectVideoFiles(srcDir)) {
      index += 1;
      const ext = path.extname(filePath).toLowerCase();
      const base = path
        .basename(filePath, ext)
        .replace(/[^a-zA-Z0-9._-]+/g, "-")
        .slice(0, 60);
      const outName = `${String(index).padStart(2, "0")}-${base}.mp4`;
      const outPath = path.join(destVideosDir, outName);

      if (ext === ".mp4") {
        fs.copyFileSync(filePath, outPath);
        outputs.push({ source: filePath, output: outPath, transcoded: false });
        continue;
      }

      if (!hasFfmpeg) {
        const fallbackPath = path.join(destVideosDir, `${String(index).padStart(2, "0")}-${base}${ext}`);
        fs.copyFileSync(filePath, fallbackPath);
        outputs.push({ source: filePath, output: fallbackPath, transcoded: false, skippedReason: "ffmpeg-missing" });
        continue;
      }

      const args = buildTranscodeArgs(filePath, outPath);
      const run = spawnSync("ffmpeg", args, { stdio: "pipe" });
      if (run.status === 0 && fs.existsSync(outPath)) {
        outputs.push({ source: filePath, output: outPath, transcoded: true });
      } else {
        const fallbackPath = path.join(destVideosDir, `${String(index).padStart(2, "0")}-${base}${ext}`);
        fs.copyFileSync(filePath, fallbackPath);
        outputs.push({
          source: filePath,
          output: fallbackPath,
          transcoded: false,
          skippedReason: `ffmpeg-exit-${run.status}`,
        });
      }
    }
  }

  return outputs;
}
