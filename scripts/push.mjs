#!/usr/bin/env node
/**
 * 把本地提交推送到 GitHub origin。
 * 没配 origin 时静默跳过；推送失败只警告，绝不阻塞提交或合并流程。
 */

import { execFileSync, spawnSync } from "node:child_process";

const QUIET = process.argv.includes("--quiet");
const TIMEOUT_MS = 60_000;
const targetRepo = process.argv.find((a) => a.startsWith("--cwd="))?.slice(6);

const ok = (m) => {
  if (!QUIET) console.log(m);
};
const warn = (m) => console.log(m);

const getRepoRoot = () => {
  try {
    return execFileSync("git", ["rev-parse", "--show-toplevel"], {
      cwd: targetRepo || process.cwd(),
      encoding: "utf8",
    }).trim();
  } catch {
    process.exit(0);
  }
};

const repoRoot = getRepoRoot();

const gitTry = (args, opts = {}) => {
  const r = spawnSync("git", args, {
    cwd: repoRoot,
    encoding: "utf8",
    ...opts,
  });
  return {
    success: r.status === 0,
    out: `${r.stdout ?? ""}${r.stderr ?? ""}`.trim(),
  };
};

if (!gitTry(["remote", "get-url", "origin"]).success) {
  ok("[push] 未配置 origin，跳过");
  process.exit(0);
}

const upstream = gitTry([
  "rev-parse",
  "--abbrev-ref",
  "--symbolic-full-name",
  "@{upstream}",
]);

if (upstream.success) {
  const ahead = gitTry(["rev-list", "--count", "@{upstream}..HEAD"]);
  if (ahead.success && Number(ahead.out) === 0) {
    ok("[push] 与 origin 已一致，无需推送");
    process.exit(0);
  }
}

const res = gitTry(["push", "--quiet", "-u", "origin", "HEAD"], {
  timeout: TIMEOUT_MS,
});

if (res.success) {
  const head = gitTry(["rev-parse", "--short", "HEAD"]).out;
  ok(`[push] 已推送到 origin · HEAD ${head}`);
  process.exit(0);
}

warn("[push] 推送失败，本地提交不受影响。常见原因：");
warn("       网络不通 / 远程有本地没有的提交（需先 git pull）/ 凭证失效");
if (res.out) {
  warn(
    res.out
      .split("\n")
      .filter(Boolean)
      .slice(0, 6)
      .map((l) => `       ${l}`)
      .join("\n")
  );
}
process.exit(1);
