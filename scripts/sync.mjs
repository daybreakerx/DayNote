#!/usr/bin/env node
/**
 * 本地同步脚本 —— 接收云端（Gemini Linux 环境）回传的代码并合并。
 * 支持单个 bundle 或自动合并分卷（*.bundle.part000, part001, ...）。
 *
 * 双击项目根目录的 sync.cmd 即可运行，也可以：
 *   node scripts/sync.mjs
 */

import { execFileSync, spawnSync } from "node:child_process";
import {
  closeSync,
  copyFileSync,
  existsSync,
  openSync,
  readdirSync,
  readSync,
  renameSync,
  rmSync,
  unlinkSync,
  writeSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  BRIDGE_DIR_NAME,
  DEFAULT_BRANCH,
  DISPLAY_NAME,
  NEXT_STEPS,
  PROJECT_SLUG,
} from "./config.mjs";

const INCOMING_NAME = `${PROJECT_SLUG}-to-local.bundle`;
const LAST_BACKUP_NAME = `${PROJECT_SLUG}-to-local.last.bundle`;
const OUTGOING_NAME = `${PROJECT_SLUG}-to-cloud.bundle`;

const MARK = {
  ok: "[ OK ]",
  warn: "[ !! ]",
  err: "[ XX ]",
  info: "[ -- ]",
};

const ok = (m) => console.log(`${MARK.ok} ${m}`);
const warn = (m) => console.log(`${MARK.warn} ${m}`);
const err = (m) => console.log(`${MARK.err} ${m}`);
const info = (m) => console.log(`${MARK.info} ${m}`);
const line = () => console.log("-".repeat(56));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const withLockRetryAsync = async (fn, tries = 5, delayMs = 500) => {
  for (let i = 1; i <= tries; i += 1) {
    try {
      return fn();
    } catch (e) {
      if (i === tries || !["EPERM", "EBUSY", "EACCES"].includes(e?.code)) {
        throw e;
      }
      await sleep(delayMs);
    }
  }
};

const renameWithRetry = (src, dst) => withLockRetryAsync(() => renameSync(src, dst));

const removeWithRetry = (filePath) =>
  withLockRetryAsync(() => {
    try {
      unlinkSync(filePath);
    } catch (e) {
      if (e?.code !== "ENOENT") throw e;
    }
  });

const moveFileWithRetry = async (src, dst) => {
  try {
    await renameWithRetry(src, dst);
  } catch (e) {
    if (e?.code !== "EXDEV") throw e;
    const xdevTmp = `${dst}.tmp`;
    copyFileSync(src, xdevTmp);
    await renameWithRetry(xdevTmp, dst);
    await removeWithRetry(src);
  }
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
    return { repoRoot, gitDir: path.resolve(repoRoot, gitDirRaw) };
  } catch {
    err("当前目录不是 git 仓库，无法同步");
    process.exit(1);
  }
};

const { repoRoot, gitDir } = getRepoInfo();
const git = (args) =>
  execFileSync("git", args, { cwd: repoRoot, encoding: "utf8" }).trim();
const gitTry = (args) => {
  const r = spawnSync("git", args, { cwd: repoRoot, encoding: "utf8" });
  return { success: r.status === 0, out: `${r.stdout ?? ""}${r.stderr ?? ""}`.trim() };
};

const bridgeDir = path.join(repoRoot, BRIDGE_DIR_NAME);
const incoming = path.join(bridgeDir, INCOMING_NAME);
const lastBackup = path.join(bridgeDir, LAST_BACKUP_NAME);
const outgoing = path.join(bridgeDir, OUTGOING_NAME);
const assembledTemp = path.join(gitDir, `${INCOMING_NAME}.assembled.tmp`);
const cloudRef = `refs/remotes/cloud/${DEFAULT_BRANCH}`;

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const listBundleParts = (dir, baseName) => {
  if (!existsSync(dir)) return [];
  const re = new RegExp(`^${escapeRegExp(baseName)}\\.part(\\d+)$`);
  return readdirSync(dir)
    .map((name) => {
      const m = name.match(re);
      return m
        ? { name, index: Number(m[1]), width: m[1].length, fullPath: path.join(dir, name) }
        : null;
    })
    .filter(Boolean)
    .sort((a, b) => a.index - b.index);
};

const checkPartContiguity = (parts) => {
  if (parts.length === 0) return { ok: false, missingName: null };
  const start = parts[0].index;
  if (start !== 0 && start !== 1) {
    return {
      ok: false,
      missingName: `${INCOMING_NAME}.part${String(0).padStart(parts[0].width, "0")}`,
    };
  }
  for (let i = 0; i < parts.length; i += 1) {
    const expected = start + i;
    if (parts[i].index !== expected) {
      return {
        ok: false,
        missingName: `${INCOMING_NAME}.part${String(expected).padStart(parts[0].width, "0")}`,
      };
    }
  }
  return { ok: true, missingName: null };
};

const writeAllSync = (fd, buf, length) => {
  let offset = 0;
  while (offset < length) {
    offset += writeSync(fd, buf, offset, length - offset);
  }
};

const assembleParts = (parts, dstFile) => {
  const buf = Buffer.allocUnsafe(1024 * 1024);
  const dstFd = openSync(dstFile, "w");
  try {
    for (const part of parts) {
      const srcFd = openSync(part.fullPath, "r");
      try {
        while (true) {
          const bytesRead = readSync(srcFd, buf, 0, buf.length, null);
          if (bytesRead <= 0) break;
          writeAllSync(dstFd, buf, bytesRead);
        }
      } finally {
        closeSync(srcFd);
      }
    }
  } finally {
    closeSync(dstFd);
  }
};

const rebuildOutgoing = () => {
  execFileSync("node", [path.join(repoRoot, "scripts", "make-bundle.mjs")], {
    cwd: repoRoot,
    stdio: "inherit",
  });
};

const pushToRemote = () => {
  const script = path.join(repoRoot, "scripts", "push.mjs");
  if (!existsSync(script)) return;
  spawnSync("node", [script], { cwd: repoRoot, stdio: "inherit" });
};

const archiveIncoming = async (state, reason = "") => {
  const suffix = reason ? `（${reason}）` : "（保留最近 1 份备份）";
  try {
    if (state.isSplit) {
      await moveFileWithRetry(state.bundlePath, lastBackup);
      for (const part of listBundleParts(bridgeDir, INCOMING_NAME)) {
        await removeWithRetry(part.fullPath);
      }
      ok(`已合并分卷并归档为 ${LAST_BACKUP_NAME}，同时清理 ${state.partCount} 个分卷${suffix}`);
    } else {
      await renameWithRetry(incoming, lastBackup);
      ok(`已将 ${INCOMING_NAME} 归档为 ${LAST_BACKUP_NAME}${suffix}`);
    }
  } catch (e) {
    warn(`未能自动归档 ${INCOMING_NAME}（可手动改名或删除）：${e.message}`);
  }
};

const readBundleHead = (file) => {
  const r = gitTry(["bundle", "list-heads", file]);
  if (!r.success) return null;
  const targetRef = `refs/heads/${DEFAULT_BRANCH}`;
  for (const l of r.out.split("\n")) {
    const parts = l.trim().split(/\s+/);
    if (parts.length === 2 && parts[1] === targetRef) return parts[0];
  }
  return null;
};

const waitForValidIncoming = async (tries = 5, delayMs = 3000) => {
  let lastOut = "";
  for (let i = 1; i <= tries; i += 1) {
    const hasSingle = existsSync(incoming);
    const parts = listBundleParts(bridgeDir, INCOMING_NAME);

    if (hasSingle && parts.length > 0) {
      return { ok: false, ambiguous: true, out: "" };
    }

    let candidatePath = incoming;
    let isSplit = false;

    if (!hasSingle && parts.length > 0) {
      isSplit = true;
      const cont = checkPartContiguity(parts);
      if (!cont.ok) {
        lastOut = `缺少分卷 ${cont.missingName}`;
        if (i < tries) {
          warn(`分卷尚未齐备（${lastOut}），可能仍在同步中，${delayMs / 1000} 秒后重试 (${i}/${tries})`);
          await sleep(delayMs);
          continue;
        }
        return { ok: false, incompleteParts: true, out: lastOut };
      }
      assembleParts(parts, assembledTemp);
      candidatePath = assembledTemp;
    } else if (!hasSingle) {
      return { ok: false, missing: true, out: "" };
    }

    const r = gitTry(["bundle", "verify", candidatePath]);
    lastOut = r.out;
    if (r.success) {
      const isIncremental = /requires th(is|ese) ref/i.test(r.out);
      return {
        ok: true,
        bundlePath: candidatePath,
        isSplit,
        partCount: parts.length,
        mode: isIncremental ? "incremental" : "full",
        out: r.out,
      };
    }

    if (/lacks these prerequisite commits/i.test(r.out)) {
      return { ok: false, missingPrereq: true, out: r.out };
    }
    if (i < tries) {
      warn(
        `${isSplit ? "分卷合并后 " : ""}bundle 校验未通过，可能仍在同步中，${delayMs / 1000} 秒后重试 (${i}/${tries})`
      );
      await sleep(delayMs);
    }
  }
  return { ok: false, missingPrereq: false, out: lastOut };
};

const main = async () => {
  try {
    line();
    console.log(`${DISPLAY_NAME} 云端同步`);
    line();

    const branchRes = gitTry(["symbolic-ref", "--short", "HEAD"]);
    if (!branchRes.success) {
      err(`当前处于 detached HEAD 状态，请先切回 ${DEFAULT_BRANCH} 分支再同步`);
      return 1;
    }
    if (branchRes.out !== DEFAULT_BRANCH) {
      err(`当前在分支 "${branchRes.out}"，并非默认分支 "${DEFAULT_BRANCH}"`);
      info(`为防止误合并，请先执行 git checkout ${DEFAULT_BRANCH} 再运行同步脚本`);
      return 1;
    }

    const headNow = git(["rev-parse", "HEAD"]);
    const outgoingParts = listBundleParts(bridgeDir, OUTGOING_NAME);
    if (!existsSync(outgoing) && outgoingParts.length === 0) {
      info("本地还没有出站包，先生成一份");
      rebuildOutgoing();
    } else if (existsSync(outgoing) && readBundleHead(outgoing) === headNow) {
      ok("出站包已是最新，跳过重建");
    } else if (!existsSync(outgoing) && outgoingParts.length > 0) {
      // 分卷状态下也校验或重建以保持最新
      info("检测到分卷出站包，检查并同步最新状态…");
      rebuildOutgoing();
    } else {
      info("本地有新提交，重建出站包");
      rebuildOutgoing();
    }

    const hasIncomingAny =
      existsSync(incoming) || listBundleParts(bridgeDir, INCOMING_NAME).length > 0;
    if (!hasIncomingAny) {
      line();
      warn(`还没有收到云端的 ${INCOMING_NAME}（或分卷 ${INCOMING_NAME}.part*）`);
      info(`把 ${BRIDGE_DIR_NAME} 设为 Drive 同步文件夹后，等云端上传即可`);
      info(`本地出站目录：${bridgeDir}`);
      return 0;
    }

    line();
    info("校验云端回传的 bundle…");
    const verified = await waitForValidIncoming();
    if (!verified.ok) {
      if (verified.ambiguous) {
        err(`同时检测到 ${INCOMING_NAME} 与分卷 ${INCOMING_NAME}.part*，入站通道冲突`);
        info(`请检查 ${BRIDGE_DIR_NAME}，清理旧残余文件后重新运行同步脚本`);
      } else if (verified.incompleteParts) {
        err(`云端分卷不完整（${verified.out}）`);
        info("请等 Drive 把所有分卷同步完成后再双击一次");
      } else if (verified.missingPrereq) {
        err("云端增量 bundle 校验失败 —— 本地仓库缺少该增量包依赖的基点提交");
        info("请让云端基于最新的出站包重新打包，或改用全量打包（超 5 MB 时 split -b 4M 分卷）回传：");
        info(`  git bundle create ${INCOMING_NAME} HEAD --branches --tags`);
      } else {
        err("云端 bundle 校验失败 —— 文件可能不完整或已损坏");
        info("等 Drive 同步完成后再双击一次；若反复失败，让云端重新打包上传");
      }
      return 1;
    }

    const splitLabel = verified.isSplit ? ` · 已自动合并 ${verified.partCount} 个分卷` : "";
    ok(`bundle 校验通过（${verified.mode === "incremental" ? "增量包" : "全量包"}${splitLabel}）`);

    const fetched = gitTry([
      "fetch",
      "--no-tags",
      verified.bundlePath,
      "+refs/heads/*:refs/remotes/cloud/*",
    ]);
    if (!fetched.success) {
      err("fetch 失败：");
      console.log(fetched.out);
      return 1;
    }

    if (gitTry(["rev-parse", "--verify", cloudRef]).success === false) {
      err(`云端 bundle 里没有 ${DEFAULT_BRANCH} 分支，无法合并`);
      return 1;
    }

    const incomingCount = Number(git(["rev-list", "--count", `HEAD..${cloudRef}`]));
    const outgoingCount = Number(git(["rev-list", "--count", `${cloudRef}..HEAD`]));

    line();
    if (incomingCount === 0) {
      ok("云端没有新提交，本地已是最新");
      await archiveIncoming(verified, "已消费/无新提交，清理入站通道");
      if (outgoingCount > 0) {
        info(`本地领先云端 ${outgoingCount} 个提交，出站包已包含这些改动`);
        pushToRemote();
      }
      return 0;
    }

    info(`云端带来 ${incomingCount} 个新提交`);
    if (outgoingCount > 0) {
      warn(`本地同时领先云端 ${outgoingCount} 个提交 —— 将产生合并提交（双向分叉）`);
    }

    const changed = git(["diff", "--name-status", `HEAD..${cloudRef}`]);
    const changedLines = changed.split("\n").filter(Boolean);
    console.log("");
    console.log("变更文件：");
    for (const l of changedLines.slice(0, 20)) console.log(`  ${l}`);
    if (changedLines.length > 20) {
      console.log(`  … 另有 ${changedLines.length - 20} 个文件`);
    }
    console.log("");

    const dirty = gitTry(["status", "--porcelain"]).out;
    if (dirty) {
      err("工作区有未提交的改动，已跳过合并");
      info("请先提交（会顺带更新出站包）或 git stash，再双击本脚本");
      console.log("");
      console.log(dirty.split("\n").slice(0, 15).join("\n"));
      return 1;
    }

    line();
    info("开始合并…");
    const merge = spawnSync("git", ["merge", "--no-edit", cloudRef], {
      cwd: repoRoot,
      encoding: "utf8",
    });

    if (merge.status !== 0) {
      const conflicts = gitTry(["diff", "--name-only", "--diff-filter=U"]).out;
      spawnSync("git", ["merge", "--abort"], { cwd: repoRoot });

      err("合并失败，已自动中止并恢复干净状态");
      if (conflicts) {
        console.log("");
        console.log("冲突文件：");
        console.log(conflicts);
        console.log("");
        info("云端和本地改了同一批文件。解决办法：");
        info(`  1. 先在本地决定保留哪一版，或手动 git merge ${cloudRef}`);
        info(`  2. 若本地改动不重要，直接 git reset --hard ${cloudRef} 跟随云端`);
      } else {
        console.log(merge.stderr || merge.stdout);
      }
      return 1;
    }

    ok("合并完成");
    line();

    await archiveIncoming(verified);

    rebuildOutgoing();
    pushToRemote();

    const ahead = gitTry(["rev-list", "--count", `${cloudRef}..HEAD`]).out;
    ok(`本地已合入云端 ${incomingCount} 个提交，当前领先云端 ${ahead} 个提交`);
    line();
    console.log("下一步：");
    for (const step of NEXT_STEPS) console.log(`  ${step}`);
    line();
    return 0;
  } finally {
    rmSync(assembledTemp, { force: true });
  }
};

main()
  .then((code) => process.exit(code))
  .catch((e) => {
    err(`脚本异常：${e.message}`);
    process.exit(1);
  });
