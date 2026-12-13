#!/usr/bin/env node
/**
 * 生成「本地 → 云端」的 bundle（超过阈值时自动按字节分卷，避开 Drive 10 MB 下载限制）。
 *
 * 由 post-commit hook 自动调用，也可以手动执行：
 *   node scripts/make-bundle.mjs
 *   node scripts/make-bundle.mjs --quiet
 */

import { execFileSync } from "node:child_process";
import {
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  readSync,
  renameSync,
  rmSync,
  statSync,
  unlinkSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as config from "./config.mjs";

const { BRIDGE_DIR_NAME, PROJECT_SLUG } = config;
const SPLIT_THRESHOLD_BYTES = config.CLOUD_SPLIT_THRESHOLD_BYTES ?? 9 * 1024 * 1024;
const PART_BYTES = config.CLOUD_PART_BYTES ?? 8 * 1024 * 1024;

const OUTGOING_NAME = `${PROJECT_SLUG}-to-cloud.bundle`;
const QUIET = process.argv.includes("--quiet");

const say = (msg) => {
  if (!QUIET) console.log(msg);
};

const sleepSync = (ms) => {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
};

// Windows 下 Google Drive 桌面端同步瞬间可能短暂锁文件，重试操作提高稳健性
const withLockRetry = (fn, tries = 5, delayMs = 300) => {
  for (let i = 1; i <= tries; i += 1) {
    try {
      return fn();
    } catch (err) {
      if (i === tries || !["EPERM", "EBUSY", "EACCES"].includes(err?.code)) {
        throw err;
      }
      sleepSync(delayMs);
    }
  }
};

const renameWithRetry = (src, dst) => withLockRetry(() => renameSync(src, dst));

const removeWithRetry = (filePath) => {
  withLockRetry(() => {
    try {
      unlinkSync(filePath);
    } catch (err) {
      if (err?.code !== "ENOENT") throw err;
    }
  });
};

const moveFileWithRetry = (src, dst) => {
  try {
    renameWithRetry(src, dst);
  } catch (err) {
    if (err?.code !== "EXDEV") throw err;
    const xdevTmp = `${dst}.tmp`;
    copyFileSync(src, xdevTmp);
    renameWithRetry(xdevTmp, dst);
    removeWithRetry(src);
  }
};

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const listBundleParts = (dir, baseName) => {
  if (!existsSync(dir)) return [];
  const re = new RegExp(`^${escapeRegExp(baseName)}\\.part(\\d+)$`);
  return readdirSync(dir)
    .map((name) => {
      const m = name.match(re);
      return m ? { name, index: Number(m[1]), fullPath: path.join(dir, name) } : null;
    })
    .filter(Boolean)
    .sort((a, b) => a.index - b.index);
};

const writeAllSync = (fd, buf, length) => {
  let offset = 0;
  while (offset < length) {
    offset += writeSync(fd, buf, offset, length - offset);
  }
};

const writeSplitParts = (srcFile, dstDir, baseName, totalBytes, partBytes) => {
  const parts = [];
  const chunkBufSize = Math.min(partBytes, 1024 * 1024);
  const buf = Buffer.allocUnsafe(chunkBufSize);
  const srcFd = openSync(srcFile, "r");

  try {
    let partIndex = 0;
    let remainingTotal = totalBytes;
    while (remainingTotal > 0) {
      const partName = `${baseName}.part${String(partIndex).padStart(3, "0")}`;
      const partPath = path.join(dstDir, partName);
      const partTmp = `${partPath}.tmp`;
      const targetPartBytes = Math.min(partBytes, remainingTotal);
      let written = 0;

      const dstFd = openSync(partTmp, "w");
      try {
        while (written < targetPartBytes) {
          const toRead = Math.min(chunkBufSize, targetPartBytes - written);
          const bytesRead = readSync(srcFd, buf, 0, toRead, null);
          if (bytesRead <= 0) {
            throw new Error(`分卷切片意外提前结束（期望剩余 ${targetPartBytes - written} 字节）`);
          }
          writeAllSync(dstFd, buf, bytesRead);
          written += bytesRead;
        }
      } finally {
        closeSync(dstFd);
      }

      renameWithRetry(partTmp, partPath);
      parts.push({ name: partName, size: written });
      remainingTotal -= written;
      partIndex += 1;
    }
  } finally {
    closeSync(srcFd);
  }

  return parts;
};

const formatSize = (bytes) => {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }
  return `${Math.round(bytes / 1024)} KB`;
};

const scriptRepoHint = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const getRepoInfo = () => {
  try {
    const repoRoot = execFileSync("git", ["rev-parse", "--show-toplevel"], {
      cwd: scriptRepoHint,
      encoding: "utf8",
    }).trim();
    const gitDirRaw = execFileSync("git", ["rev-parse", "--git-dir"], {
      cwd: repoRoot,
      encoding: "utf8",
    }).trim();
    const gitDir = path.resolve(repoRoot, gitDirRaw);
    return { repoRoot, gitDir };
  } catch {
    console.error("错误：当前目录不是 git 仓库");
    process.exit(1);
  }
};

const { repoRoot, gitDir } = getRepoInfo();
const bridgeDir = path.join(repoRoot, BRIDGE_DIR_NAME);

if (!existsSync(bridgeDir)) {
  mkdirSync(bridgeDir, { recursive: true });
}

const target = path.join(bridgeDir, OUTGOING_NAME);
// 先在 .git/ 内生成并校验完整包，避免 >10 MB 的临时包被 Google Drive 提前同步
const stageTemp = path.join(gitDir, `${OUTGOING_NAME}.staging.tmp`);

let bundleResult;
try {
  // --branches --tags 只打包本地分支和 tag，避免把 refs/remotes/cloud/* 带入云端
  execFileSync("git", ["bundle", "create", stageTemp, "HEAD", "--branches", "--tags"], {
    cwd: repoRoot,
    stdio: QUIET ? "ignore" : "inherit",
  });

  execFileSync("git", ["bundle", "verify", stageTemp], {
    cwd: repoRoot,
    stdio: QUIET ? "ignore" : "inherit",
  });

  const totalBytes = statSync(stageTemp).size;
  if (totalBytes <= SPLIT_THRESHOLD_BYTES) {
    moveFileWithRetry(stageTemp, target);
    for (const oldPart of listBundleParts(bridgeDir, OUTGOING_NAME)) {
      removeWithRetry(oldPart.fullPath);
    }
    bundleResult = { split: false, totalBytes, parts: [] };
  } else {
    const parts = writeSplitParts(stageTemp, bridgeDir, OUTGOING_NAME, totalBytes, PART_BYTES);
    removeWithRetry(stageTemp);
    if (existsSync(target)) {
      removeWithRetry(target);
    }
    const keepNames = new Set(parts.map((p) => p.name));
    for (const oldPart of listBundleParts(bridgeDir, OUTGOING_NAME)) {
      if (!keepNames.has(oldPart.name)) {
        removeWithRetry(oldPart.fullPath);
      }
    }
    bundleResult = { split: true, totalBytes, parts };
  }
} finally {
  rmSync(stageTemp, { force: true });
}

const guideSrc = path.join(repoRoot, "AGENTS.md");
const guideDst = path.join(bridgeDir, "README.md");
const guideTmp = path.join(bridgeDir, "README.md.tmp");

if (existsSync(guideSrc)) {
  const bundleLines = bundleResult.split
    ? [
        `> - \`${bundleResult.parts[0].name}\` ~ \`${bundleResult.parts[bundleResult.parts.length - 1].name}\`（共 ${bundleResult.parts.length} 卷，合计 ${formatSize(bundleResult.totalBytes)}）—— 已超阈值自动分卷，下载全部分卷后先执行 \`cat ${OUTGOING_NAME}.part* > ${OUTGOING_NAME} && git bundle list-heads ${OUTGOING_NAME}\` 合并校验，再用它 clone`,
      ]
    : [`> - \`${OUTGOING_NAME}\` —— 本地最新代码，用它 clone`];

  const header = [
    "<!-- 此文件由 scripts/make-bundle.mjs 自动生成，每次本地提交都会刷新。",
    "     请勿直接编辑，要改请改仓库里的 AGENTS.md -->",
    "",
    "> **如果你是云端 Agent，从这一步开始读。**",
    "> 这份文件就是本项目的完整操作规范，读完再动手。",
    ">",
    "> 先确认你所在的同步文件夹里有这两样东西：",
    ...bundleLines,
    "> - `README.md` —— 就是你正在读的这份说明",
    "",
    "",
  ].join("\n");

  writeFileSync(guideTmp, header + readFileSync(guideSrc, "utf8"), "utf8");
  renameWithRetry(guideTmp, guideDst);
  say(`云端操作规范已同步到 ${BRIDGE_DIR_NAME}/README.md`);
}

const head = execFileSync("git", ["rev-parse", "--short", "HEAD"], {
  cwd: repoRoot,
  encoding: "utf8",
}).trim();

if (bundleResult.split) {
  say(
    `${OUTGOING_NAME} 已分卷更新（${bundleResult.parts.length} 卷）· HEAD ${head} · ${formatSize(bundleResult.totalBytes)}`
  );
} else {
  say(`${OUTGOING_NAME} 已更新 · HEAD ${head} · ${formatSize(bundleResult.totalBytes)}`);
}
