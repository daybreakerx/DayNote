#!/usr/bin/env node
/**
 * 生成「本地 → 云端」的 bundle。
 *
 * 由 post-commit hook 自动调用，也可以手动执行：
 *   node scripts/make-bundle.mjs
 *   node scripts/make-bundle.mjs --quiet
 */

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { BRIDGE_DIR_NAME, PROJECT_SLUG } from "./config.mjs";

const OUTGOING_NAME = `${PROJECT_SLUG}-to-cloud.bundle`;
const QUIET = process.argv.includes("--quiet");

const say = (msg) => {
  if (!QUIET) console.log(msg);
};

// Windows 下 Google Drive 桌面端同步瞬间可能短暂锁文件，重试 rename 提高稳健性
const renameWithRetry = (src, dst, tries = 5, delayMs = 300) => {
  for (let i = 1; i <= tries; i += 1) {
    try {
      renameSync(src, dst);
      return;
    } catch (err) {
      if (i === tries || !["EPERM", "EBUSY", "EACCES"].includes(err?.code)) {
        throw err;
      }
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, delayMs);
    }
  }
};

const getRepoRoot = () => {
  try {
    return execFileSync("git", ["rev-parse", "--show-toplevel"], {
      encoding: "utf8",
    }).trim();
  } catch {
    console.error("错误：当前目录不是 git 仓库");
    process.exit(1);
  }
};

const repoRoot = getRepoRoot();
const bridgeDir = path.join(repoRoot, BRIDGE_DIR_NAME);

if (!existsSync(bridgeDir)) {
  mkdirSync(bridgeDir, { recursive: true });
}

const target = path.join(bridgeDir, OUTGOING_NAME);
const temp = path.join(bridgeDir, `${OUTGOING_NAME}.tmp`);

// --branches --tags 只打包本地分支和 tag，避免把 refs/remotes/cloud/* 带入云端
execFileSync("git", ["bundle", "create", temp, "HEAD", "--branches", "--tags"], {
  cwd: repoRoot,
  stdio: QUIET ? "ignore" : "inherit",
});

execFileSync("git", ["bundle", "verify", temp], {
  cwd: repoRoot,
  stdio: QUIET ? "ignore" : "inherit",
});

renameWithRetry(temp, target);

const guideSrc = path.join(repoRoot, "AGENTS.md");
const guideDst = path.join(bridgeDir, "README.md");
const guideTmp = path.join(bridgeDir, "README.md.tmp");

if (existsSync(guideSrc)) {
  const header = [
    "<!-- 此文件由 scripts/make-bundle.mjs 自动生成，每次本地提交都会刷新。",
    "     请勿直接编辑，要改请改仓库里的 AGENTS.md -->",
    "",
    "> **如果你是云端 Agent，从这一步开始读。**",
    "> 这份文件就是本项目的完整操作规范，读完再动手。",
    ">",
    "> 先确认你所在的同步文件夹里有这两样东西：",
    `> - \`${OUTGOING_NAME}\` —— 本地最新代码，用它 clone`,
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

const sizeKb = Math.round(statSync(target).size / 1024);
say(`${OUTGOING_NAME} 已更新 · HEAD ${head} · ${sizeKb} KB`);
