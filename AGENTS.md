# DayNote — 工程与协作规范

## 项目概览

**DayNote** 是一款基于 **Tauri v2 + React 19 + CodeMirror 6** 的本地桌面多浮窗自由贴纸便签应用，以**本地纯净 Markdown 目录**为唯一数据真源（窗口几何与样式状态解耦至隐藏目录 `.daynote/meta.json` 并通过 OS FileId + 内容哈希追踪重命名，`.md` 正文与用户自定义 YAML Frontmatter 零污染、天然兼容 Obsidian 双链/图片与 Git）。

## 仓库结构

```text
DayNote/
├── crates/
│   └── daynote-core/          # 纯 Rust 核心库：纯净 Markdown 读写、.daynote/meta.json 外部元数据、三层重命名追踪与图片资产存储（零 GUI 依赖）
├── src-tauri/                 # Tauri v2 薄壳：多浮窗管理、独立文档窗口、自定义托盘面板、动态全局快捷键、设置管理、文件监听、应用内更新、平台隔离层
│   ├── capabilities/          # 窗口权限清单（default.json 便签 / document.json 独立文档 / cheatsheet.json 速查 / note-popup.json 便签浮层 / updater.json 更新 / settings.json 设置 / tray.json 托盘菜单）
│   ├── nsis/                  # NSIS 中文安装向导品牌配图与钩子脚本
│   └── src/
│       ├── platform/          # windows.rs / macos.rs / linux.rs 按平台隔离窗口行为、MSIX 识别与系统入口
│       ├── sync/              # 可选云同步客户端（PKCE 登录、OS Keyring 凭据、增量 pull/push、SSE 监听、WebP 资产同步、头像本地缓存、桌面付费目录/结账与同步耗时埋点）
│       ├── document.rs        # 单文件 Markdown 独立文档窗口管理、外部变更监听与文件关联打开
│       ├── dock.rs            # 屏幕边缘吸附贴边隐藏、双模式外观与多窗错位排布
│       ├── cheatsheet.rs      # 浮动语法与快捷键速查窗口
│       ├── note_popup.rs      # 便签溢出菜单 / 弹窗浮层窗口
│       ├── utility_reveal.rs  # 工具类浮窗显示定位与焦点管理
│       ├── i18n.rs            # Rust 端中英双语解析与全局语言状态
│       ├── settings.rs        # 设置持久化、数据目录切换、开机自启与动态全局快捷键冲突检测
│       ├── tray.rs            # 自定义无边框托盘弹出面板与隐藏便签快速恢复
│       ├── watcher.rs         # 数据目录实时监听与外部重命名同步
│       └── updater.rs         # tauri-plugin-updater 状态机（6h 后台巡检、休眠唤醒与断网恢复单版本一次提醒、后台下载 ReadyToInstall、跳过版本与失败重试）
├── src/                       # React 19 + TypeScript + Tailwind + CodeMirror 6 (Obsidian Live Preview)
│   ├── components/            # StickyNoteWindow / MarkdownEditor / DocumentWindow / DocumentFindBar / SettingsWindow / AccountSettingsPanel / DesktopBillingSection / DesktopNowPayModal / McpSettingsPanel / MarkdownFileAssocCard / UnreferencedAssetsPanel / TrayMenuWindow / TrayPreviewWindow / NotePopupWindow / CheatSheetWindow / UpdaterWindow / AppIcon / Tooltip
│   ├── lib/bridge/            # Tauri IPC 抽象层（noteBridge / settingsBridge / syncBridge / trayBridge / updaterBridge，含浏览器 Mock 降级）
│   └── editor/                # CodeMirror 6 实时预览（含 YAML Frontmatter 属性卡片、Obsidian 双链与内联图片预览）
├── packaging/
│   └── msix/                  # Microsoft Store MSIX 清单模板（AppxManifest.xml）与规范图标资产
├── bucket/
│   └── daynote.json           # Scoop 个人 Bucket 清单（发版后由 Actions 自动更新版本与 SHA256）
├── .github/workflows/
│   ├── release.yml            # 推送 v* tag 自动构建 Windows NSIS + 签名 + Draft Release + gh-pages + MSIX
│   └── publish-packages.yml   # Release 发布后自动同步更新 Scoop 清单与提交 WinGet PR
└── scripts/                   # 发版版本号同步（bump-version.mjs）与 MSIX 打包（build-msix.ps1）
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
- **应用内更新**：`tauri-plugin-updater` 采用双端点顺序回退（优先 R2 公开镜像 `https://releases-note.daybreaker.cn/latest.json`，回退 `https://github.com/daybreakerx/DayNote/releases/latest/download/latest.json`），公钥已写入 `src-tauri/tauri.conf.json`，签名私钥保存在本地仓库外及 GitHub Actions Secret `TAURI_SIGNING_PRIVATE_KEY`（严禁入库）。
- **标准发版流程**（执行前必须先征得用户确认）：
  1. `pnpm bump <x.y.z>` 同步版本号，提交并推送至 `origin main`。
  2. 打 `v<x.y.z>` tag 并推送，触发 `.github/workflows/release.yml`：
     - 自动校验、构建 Windows NSIS `.exe` + `.sig` + `latest.json` 并生成 **Draft Release**；
     - 自动同步 `.exe` 到独立 `gh-pages` 分支；
     - 自动打包 `DayNote_<x.y.z>_x64.msix` 并上传为 Workflow Artifact（供上传微软商店更新）。
  3. 在 GitHub Releases 核对 Draft 更新说明并点击 **Publish release**，自动触发 `.github/workflows/publish-packages.yml`：
     - 将更新说明同步到 Release `latest.json`，并将安装包与改写镜像 URL 后的 `latest.json` 同步到独立 R2 公开桶（`releases-note.daybreaker.cn`）；
     - 自动计算 SHA256 并更新 `bucket/daynote.json`（Scoop）；
     - 使用 `WINGET_TOKEN` Secret 自动向 `microsoft/winget-pkgs` 提 PR 更新 WinGet（`Daybreaker.DayNote`）。

## 架构红线

1. **核心逻辑下沉**：Markdown 解析、Frontmatter 序列化、原子写盘、便签索引逻辑必须放在 `crates/daynote-core`，严禁引入任何 Tauri / GTK / Win32 依赖。
2. **平台差异隔离**：所有 Windows（Mica/Acrylic、Win32 窗口层级）、macOS（Vibrancy/NSWindowLevel）、Linux 平台代码必须放在 `src-tauri/src/platform/` 下，用 `#[cfg(target_os = "...")]` 隔离。
3. **前端 IPC 统一走 `src/lib/bridge/`**：组件不直接散落调用 `@tauri-apps/api`，确保浏览器单测与非 Tauri 预览可用。
4. **本地 `.md` 零损耗与离线优先**：便签正文直接以原始纯文本 Markdown 保存，不得引入会改写用户 Markdown 语法的富文本序列化层；云同步为显式可选能力，未登录时不发起任何云同步与账号相关请求。
5. **跨端同步边界**：云端后端位于同级私有仓库 `../DayNote-Cloud`（协议契约以 `../DayNote-Cloud/packages/shared/src/schemas.ts` 为准）。仅同步便签内容、`starred`、`mcp_visible`、`color` 与 WebP 图片，窗口几何与 `pinned` 置顶状态仅保留在本地 `.daynote/meta.json`；`pnpm tauri dev` 默认隔离至 `.daynote-dev/`（配置、Keyring 命名空间与便签目录均独立），可在根目录放置本地忽略的 `.env.dev`（设置 `DAYNOTE_CLOUD_CN_URL` / `DAYNOTE_CLOUD_GLOBAL_URL` 或 `DAYNOTE_CLOUD_URL`）通过 `start.cmd` 直连测试服端到端联调。

## 文档书写规范（README.md）

1. **只描述当前最新状态**：`README.md` 是面向普通用户的产品说明，始终以现态直接陈述当前功能、体验与用法；严禁写入历史演进、重构背景或版本对比措辞（如“彻底解耦”“不再……”“升级后”“兼容旧版”等，版本变更统一写在 GitHub Release Notes 中）。
2. **避免防御性措辞与内部实现口吻**：不要写“不向文件内写入私有字段”“不会覆盖/破坏……”“三层追踪机制”等防御性或面向开发者的内部实现表述，改用简洁、正向、克制的产品语言说明用户能直接感知的能力。

## 自动化 E2E 测试

- **L2 九窗 Mock 回归（零密钥，浏览器 Mock Bridge）**：在 `e2e/` 安装依赖后运行 `pnpm --dir e2e test:mock`（更新 Linux 基线用 `pnpm --dir e2e test:mock:update`），覆盖 `src/App.tsx` 全部 9 个窗口视图、健康断言与核心视图截图基线。
- **L3 真 Windows Debug 桌面同步（隔离 `DAYNOTE_PROFILE_DIR` / `DAYNOTE_DIR`）**：先构建 Debug 二进制（`cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol`），再运行 `pnpm --dir e2e test:desktop`；离线本地持久化用例零密钥可跑，跨端云同步用例需配置 Staging 测试环境变量。
- **测试隔离边界**：`DAYNOTE_PROFILE_DIR` 启用时自动跳过单实例锁与 `HKCU` 文件关联注册；`DAYNOTE_E2E_AUTH_URL_FILE` PKCE URL 捕获钩子仅在 `#[cfg(debug_assertions)]` 编译生效，Release 构建完全剔除。
- **跨仓 QA 与归档约定**：完整多端 QA 矩阵与产物归档规范见同级伴随文档 `../DayNote-Cloud/docs/qa-automation.md`。

## Git 与提交规范

1. 严禁把 `node_modules/`、`target/`、构建产物、密钥或大体积媒体提交入库。
2. **日常提交与推送免确认**：完成校验后可直接 `git commit` 并推送至 `origin main`，无需向用户二次确认；**仅在发布新 Release（执行 `pnpm bump`、打 `v*` tag 或触发正式构建发布）前必须先征得用户确认**。
