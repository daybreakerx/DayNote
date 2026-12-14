# DayNote — 工程与协作规范

## 项目概览

**DayNote** 是一款基于 **Tauri v2 + React 19 + CodeMirror 6** 的本地桌面多浮窗自由贴纸便签应用，以**本地 Markdown 目录**为唯一数据真源（YAML Frontmatter 存储窗口几何与样式状态，正文为纯 Markdown，天然兼容 Obsidian / Git）。

## 仓库结构

```text
DayNote/
├── crates/
│   └── daynote-core/          # 纯 Rust 核心库：Markdown + YAML Frontmatter 读写、原子保存、数据模型（零 GUI 依赖）
├── src-tauri/                 # Tauri v2 薄壳：多浮窗管理、系统托盘、全局快捷键、平台隔离层
│   └── src/platform/          # windows.rs / macos.rs / linux.rs 按平台隔离窗口特效与置顶/贴桌面行为
├── src/                       # React 19 + TypeScript + Tailwind + CodeMirror 6 (Obsidian Live Preview)
│   ├── lib/bridge/            # Tauri IPC 抽象层（含浏览器 Mock 降级，支持纯 Vite 预览与单测）
│   └── editor/                # CodeMirror 6 实时预览插件与样式
├── scripts/                   # Gemini-Cloud-Sync 同步脚本
├── .githooks/                 # post-commit 自动刷新出站 bundle 与推 origin
└── sync.cmd                   # Windows 本地一键同步入口
```

## 开发与校验命令

- 前端依赖安装：`pnpm install --frozen-lockfile`
- 前端检查与单测：`pnpm typecheck && pnpm test && pnpm build`
- Rust 核心单测：`cargo test -p daynote-core`
- Rust 全工作区检查：`cargo check --workspace`
- 本地桌面开发预览（Windows / macOS）：`pnpm tauri dev`

## 架构红线

1. **核心逻辑下沉**：Markdown 解析、Frontmatter 序列化、原子写盘、便签索引逻辑必须放在 `crates/daynote-core`，严禁引入任何 Tauri / GTK / Win32 依赖。
2. **平台差异隔离**：所有 Windows（Mica/Acrylic、Win32 窗口层级）、macOS（Vibrancy/NSWindowLevel）、Linux 平台代码必须放在 `src-tauri/src/platform/` 下，用 `#[cfg(target_os = "...")]` 隔离。
3. **前端 IPC 统一走 `src/lib/bridge/`**：组件不直接散落调用 `@tauri-apps/api`，确保浏览器单测与非 Tauri 预览可用。
4. **本地 `.md` 零损耗**：便签正文直接以原始纯文本 Markdown 保存，不得引入会改写用户 Markdown 语法的富文本序列化层。

---

## 云端（Gemini 沙盒）协作与同步规范

本项目通过 Google Drive 中的 `daynote-sync-bridge/` 文件夹与本地 Windows 主仓库互传 Git bundle。

### 沙盒环境初始化参考
> **云端注意事项**：
> - 具体环境以现场探测为准；若缺新版 Node / `pnpm` / Rust，统一装在 `$HOME` 下（如 `$HOME/.local`、`$HOME/.cargo`），避免依赖系统全局目录。
> - `/tmp` 空间有限且可能在多轮对话间被清理，代码仓库（`work/`）与构建缓存（含 Rust `target/`）请放在 `$HOME` 下；若用 `apt-get` 装过系统依赖，顺手 `sudo -n apt-get clean`。
> - 完成任务后务必及时提交、打增量 bundle 并上传至 Google Drive，以免会话结束丢失进度。

```bash
# 按需参考：Node 22 + pnpm + Rust + Tauri v2 系统依赖（均幂等，已存在可跳过）
set -euo pipefail
if [ ! -x "$HOME/.local/node-v22/bin/node" ]; then
  NODE_TAR=$(curl -fsSL https://nodejs.org/dist/latest-v22.x/SHASUMS256.txt | awk '/linux-x64\.tar\.xz$/ {print $2}')
  curl -fsSL "https://nodejs.org/dist/latest-v22.x/$NODE_TAR" -o "/tmp/$NODE_TAR"
  mkdir -p "$HOME/.local/node-v22"
  tar -xJf "/tmp/$NODE_TAR" -C "$HOME/.local/node-v22" --strip-components=1
  rm -f "/tmp/$NODE_TAR"
fi
export PATH="$HOME/.local/node-v22/bin:$HOME/.cargo/bin:$PATH"
command -v pnpm >/dev/null 2>&1 || npm i -g pnpm --no-fund --no-audit
if [ ! -x "$HOME/.cargo/bin/cargo" ]; then
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
# 仅在需要 cargo check src-tauri 时安装 GTK/WebKitGTK 开发库：
# if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
#   sudo -n apt-get update && sudo -n apt-get install -y --no-install-recommends \
#     pkg-config build-essential libwebkit2gtk-4.1-dev libgtk-3-dev \
#     libayatana-appindicator3-dev librsvg2-dev libssl-dev && sudo -n apt-get clean
# fi
```

### 开工步骤
1. **先按目录名定位**：在 Google Drive 搜索文件夹 `daynote-sync-bridge` 拿到父文件夹 ID，列出目录内文件；检查是否已有未消费的 `daynote-to-local.bundle`（或分卷 `daynote-to-local.bundle.part*`）——若有，先提醒用户本地运行 `sync.cmd`。下载 `daynote-to-cloud.bundle` 到 `$HOME` 下（若已自动分卷为 `.part000`、`part001`…，下载全部后先执行 `cat daynote-to-cloud.bundle.part* > daynote-to-cloud.bundle`）。
2. **校验并完整克隆**（**严禁 `--depth` 浅克隆**；克隆到 `$HOME` 下的 `work/`）：

```bash
git bundle list-heads daynote-to-cloud.bundle
git clone -b main daynote-to-cloud.bundle work
cd work
git config user.name "Gemini Cloud"
git config user.email "cloud-agent@local"
git log --oneline -n 5
```

3. **验证边界**：
   - **云端可跑检查**：`pnpm install --frozen-lockfile`、`pnpm typecheck`、`pnpm test`、`pnpm build`、`cargo test -p daynote-core`、`cargo check --workspace`（安装 GTK/WebKitGTK 依赖后）。
   - **留待本地验证**：`pnpm tauri dev` 多浮窗实机交互、系统托盘、全局快捷键、Windows WebView2 渲染与安装包打包。

### 收工回传（必做）
1. 上传前确认 Drive 的 `daynote-sync-bridge` 目录内**既没有**未消费的 `daynote-to-local.bundle`，**也没有**残留的 `daynote-to-local.bundle.part*`。
2. 使用**增量打包**（单次 Drive 上传因 base64-over-HTTP 传输限制建议 ≤ 5 MB，严禁提交 `node_modules/`、`target/` 或大体积二进制）：

```bash
git status
git add -A
git commit -m "feat: 用中文简述本轮改动"
git bundle create ../daynote-to-local.bundle HEAD main ^origin/main
git bundle verify ../daynote-to-local.bundle
```

3. 校验通过且确认包含 `refs/heads/main` 后：
   - 若 `≤ 5 MB`：直接上传为 `daynote-to-local.bundle`。
   - 若需全量回传（`git bundle create ../daynote-to-local.bundle HEAD --branches --tags`）或单包超过 `5 MB`：先执行 `split -b 4M -d -a 3 ../daynote-to-local.bundle ../daynote-to-local.bundle.part` 切片并上传全部 `.part*`，然后提醒用户在本地双击 `sync.cmd` 自动合并。

### Git 与同步红线
1. 严禁浅克隆（`--depth`）或改写已回传的提交历史（`reset --hard` / `rebase` / `--amend`）。
2. 严禁把 `daynote-sync-bridge/`、`node_modules/`、`target/`、构建产物、密钥或大体积媒体提交入库。
3. **日常提交与推送免确认**：完成校验后可直接 `git commit` 并推送至 `origin main`，无需向用户二次确认；**仅在发布新 Release（执行 `pnpm bump`、打 `v*` tag 或触发正式构建发布）前必须先征得用户确认**。
