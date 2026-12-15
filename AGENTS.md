# DayNote — 工程与协作规范

## 项目概览

**DayNote** 是一款基于 **Tauri v2 + React 19 + CodeMirror 6** 的本地桌面多浮窗自由贴纸便签应用，以**本地纯净 Markdown 目录**为唯一数据真源（窗口几何与样式状态解耦至隐藏目录 `.daynote/meta.json` 并通过 OS FileId + 内容哈希追踪重命名，`.md` 正文与用户自定义 YAML Frontmatter 零污染、天然兼容 Obsidian 双链/图片与 Git）。

## 仓库结构

```text
DayNote/
├── crates/
│   └── daynote-core/          # 纯 Rust 核心库：纯净 Markdown 读写、.daynote/meta.json 外部元数据、三层重命名追踪与图片资产存储（零 GUI 依赖）
├── src-tauri/                 # Tauri v2 薄壳：多浮窗管理、自定义托盘面板、动态全局快捷键、设置管理、文件监听、应用内更新、平台隔离层
│   ├── capabilities/          # 窗口权限清单（default.json 便签 / updater.json 更新 / settings.json 设置 / tray.json 托盘菜单）
│   ├── nsis/                  # NSIS 中文安装向导品牌配图与钩子脚本
│   └── src/
│       ├── platform/          # windows.rs / macos.rs / linux.rs 按平台隔离窗口行为、MSIX 识别与系统入口
│       ├── settings.rs        # 设置持久化、数据目录切换、开机自启与动态全局快捷键冲突检测
│       ├── tray.rs            # 自定义无边框托盘弹出面板与隐藏便签快速恢复
│       ├── watcher.rs         # 数据目录实时监听与外部重命名同步
│       └── updater.rs         # tauri-plugin-updater 状态机、30s 超时防重入检查、独立更新浮窗与进度事件
├── src/                       # React 19 + TypeScript + Tailwind + CodeMirror 6 (Obsidian Live Preview)
│   ├── components/            # StickyNoteWindow / MarkdownEditor / SettingsWindow / TrayMenuWindow / UpdaterWindow / Tooltip
│   ├── lib/bridge/            # Tauri IPC 抽象层（noteBridge / settingsBridge / trayBridge / updaterBridge，含浏览器 Mock 降级）
│   └── editor/                # CodeMirror 6 实时预览（含 YAML Frontmatter 属性卡片、Obsidian 双链与内联图片预览）
├── packaging/
│   └── msix/                  # Microsoft Store MSIX 清单模板（AppxManifest.xml）与规范图标资产
├── bucket/
│   └── daynote.json           # Scoop 个人 Bucket 清单（发版后由 Actions 自动更新版本与 SHA256）
├── .github/workflows/
│   ├── release.yml            # 推送 v* tag 自动构建 Windows NSIS + 签名 + Draft Release + gh-pages + MSIX
│   └── publish-packages.yml   # Release 发布后自动同步更新 Scoop 清单与提交 WinGet PR
├── scripts/                   # 发版版本号同步（bump-version.mjs）、MSIX 打包（build-msix.ps1）与云端同步脚本
├── .githooks/                 # post-commit 自动刷新出站 bundle 与推 origin
└── sync.cmd                   # Windows 本地一键同步入口
```

## 开发与校验命令

- 前端依赖安装：`pnpm install --frozen-lockfile`
- 前端检查与单测：`pnpm typecheck && pnpm test && pnpm build`
- Rust 核心单测：`cargo test -p daynote-core`
- Rust 全工作区检查：`cargo check --workspace`
- 本地桌面开发预览（Windows / macOS，自动隔离至 `.daynote-dev/`，不触碰正式用户数据与系统自启注册表）：`pnpm tauri dev`（或双击 `start.cmd`；加 `--clean` 或运行 `pnpm dev:clean` 可清空测试数据）
- 同步三处版本号（`package.json` / `tauri.conf.json` / `Cargo.toml`）：`pnpm bump <x.y.z>`
- 本地打包 Microsoft Store MSIX：`powershell -ExecutionPolicy Bypass -File scripts/build-msix.ps1`

## 发布与多渠道分发流水线

- **GitHub 远端**：`https://github.com/daybreakerx/DayNote.git`（Public）
- **Microsoft Store**：MSIX 应用（Product Identity `Daybreaker.DayNote`，Store ID `9P3XSNWM5Q2J`，`https://apps.microsoft.com/detail/9P3XSNWM5Q2J`）
- **应用内更新**：`tauri-plugin-updater` 读取 `https://github.com/daybreakerx/DayNote/releases/latest/download/latest.json`，公钥已写入 `src-tauri/tauri.conf.json`，签名私钥保存在本地仓库外及 GitHub Actions Secret `TAURI_SIGNING_PRIVATE_KEY`（严禁入库）。
- **标准发版流程**（执行前必须先征得用户确认）：
  1. `pnpm bump <x.y.z>` 同步版本号，提交并推送至 `origin main`。
  2. 打 `v<x.y.z>` tag 并推送，触发 `.github/workflows/release.yml`：
     - 自动校验、构建 Windows NSIS `.exe` + `.sig` + `latest.json` 并生成 **Draft Release**；
     - 自动同步 `.exe` 到独立 `gh-pages` 分支；
     - 自动打包 `DayNote_<x.y.z>_x64.msix` 并上传为 Workflow Artifact（供上传微软商店更新）。
  3. 在 GitHub Releases 核对 Draft 更新说明并点击 **Publish release**，自动触发 `.github/workflows/publish-packages.yml`：
     - 自动计算 SHA256 并更新 `bucket/daynote.json`（Scoop）；
     - 使用 `WINGET_TOKEN` Secret 自动向 `microsoft/winget-pkgs` 提 PR 更新 WinGet（`Daybreaker.DayNote`）。

## 架构红线

1. **核心逻辑下沉**：Markdown 解析、Frontmatter 序列化、原子写盘、便签索引逻辑必须放在 `crates/daynote-core`，严禁引入任何 Tauri / GTK / Win32 依赖。
2. **平台差异隔离**：所有 Windows（Mica/Acrylic、Win32 窗口层级）、macOS（Vibrancy/NSWindowLevel）、Linux 平台代码必须放在 `src-tauri/src/platform/` 下，用 `#[cfg(target_os = "...")]` 隔离。
3. **前端 IPC 统一走 `src/lib/bridge/`**：组件不直接散落调用 `@tauri-apps/api`，确保浏览器单测与非 Tauri 预览可用。
4. **本地 `.md` 零损耗**：便签正文直接以原始纯文本 Markdown 保存，不得引入会改写用户 Markdown 语法的富文本序列化层。

## 文档书写规范（README.md）

1. **只描述当前最新状态**：`README.md` 是面向普通用户的产品说明，始终以现态直接陈述当前功能、体验与用法；严禁写入历史演进、重构背景或版本对比措辞（如“彻底解耦”“不再……”“升级后”“兼容旧版”等，版本变更统一写在 GitHub Release Notes 中）。
2. **避免防御性措辞与内部实现口吻**：不要写“不向文件内写入私有字段”“不会覆盖/破坏……”“三层追踪机制”等防御性或面向开发者的内部实现表述，改用简洁、正向、克制的产品语言说明用户能直接感知的能力。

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
