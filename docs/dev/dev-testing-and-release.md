# 本地隔离、E2E 测试与多渠道发版避坑

> **阅读时机**：修改构建/开发脚本、CI workflow、E2E 测试、应用内更新器、MSIX/NSIS 打包配置或执行发版前阅读。

---

## 1. 开发环境与多实例隔离

- **全链路隔离**：`pnpm tauri dev` / Debug 构建默认隔离在 `.daynote-dev/`，覆盖便签目录、应用配置、WebView2 数据目录（`.daynote-dev/webview`）、OS Keyring 命名空间与单实例锁，确保开发调试不会污染正式用户数据或系统自启注册表。
- **统一窗口构造器**：所有新窗口（含浮层、速查、设置、托盘、独立文档）必须经统一构造器 `webview_window_builder` 创建，确保继承隔离后的 WebView2 数据目录，避免开发态与正式版 WebView2 锁冲突。
- **云端测试服联调**：在根目录放置 gitignored `.env.dev`（配置 `DAYNOTE_CLOUD_CN_URL` / `DAYNOTE_CLOUD_GLOBAL_URL` 或 `DAYNOTE_CLOUD_URL`），通过 `start.cmd` 或 `pnpm dev:test` 直连测试服。

## 2. Windows 本地构建与脚本常见坑

- **Vite Watcher 防文件锁 `EBUSY`**：`vite.config.ts` 的 `server.watch.ignored` 必须持续忽略 `.daynote-dev`、`dist`、`target`、`src-tauri`、`crates`、`e2e`，否则 Cargo 编译或测试写盘会触发 Windows 文件锁报错。
- **PowerShell 5.1 编码陷阱**：Windows 默认 PowerShell 5.1 读写含中文文件（如 MSIX `AppxManifest.xml` 模板）必须显式指定 UTF-8 编码，不可依赖默认 ANSI/GBK 代码页。
- **代码分包边界**：`vite.config.ts` 仅将首屏必用的核心 Lezer/CodeMirror 包合入基础 chunk，不要把 `@codemirror/language-data` 的按需语言解析器全部打入首屏。

## 3. 自动化 E2E 测试体系与隔离红线

- **三档正交标签**：
  - `@smoke`：覆盖 9 个窗口视图基础健康与无异常渲染，用于极速探活与 PR 轻门禁。
  - `@golden`：覆盖核心主窗交互、基础基线与桌面核心同步流，用于发版前必过门禁（运行 `@smoke|@golden`）。
  - 全量（不传 `--grep`）：追加深度交互（多 Tab、待办与代码块、字号缩放、双主题与语言切换、非原生控件校验、查找/大纲、托盘筛选及次级窗状态切换），以业务断言与健康断言为主，不盲目新增像素基线。
- **跨平台启动器与局部跑边界**：
  - 本地统一经 `node e2e/scripts/run-e2e.mjs` 执行（如 Linux 环境显式传 `--suite mock --scope full`），本地默认注入 `E2E_SKIP_BASELINES=1` 跳过像素基线比对（显式传 `--baselines`、`--update-baselines` 或 `CI=true` 开启；更新基线模式使用 `UPDATE_BASELINES=1`）。
  - 非 Windows 环境传入 `--suite desktop` 或 `--suite all` 会直接预检报错退出，拒绝静默跳过；仅跑 `--suite mock` 的归档报告标注为 `PARTIAL (L2 only)`，不可作为全量或发版放行证据。
- **L2 Mock 回归边界（零密钥）**：
  - 托盘桥接中的 `openSettings` / `openCheatSheet` / `quitApp` / `hideTrayMenu` 在浏览器 Mock 下为 no-op，L2 仅验证列表、搜索与状态过滤闭环，不断言跨窗跳转；`localStorage` 保存仅验证 Mock 状态闭环，真实持久化与 OS Keyring 归属 L3。
  - 独立 `note-popup` 浮层默认无宿主状态（`/?view=note-popup` 返回 `null`），通过 `?view=note-popup&mockKind=more-menu|welcome-guide|sync-alert|overflow-tabs&theme=light|dark` 可在浏览器 Mock / L2 中注入四种业务状态并校验窄窗边界与交互。
- **L3 真 Windows Debug 桌面同步**：
  - 先构建带自定义协议特性的 Debug 二进制：`cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol`，再通过启动器执行 `--suite desktop`（或 `pnpm --dir e2e test:desktop`）。
  - 离线本地持久化用例零密钥可跑；跨端云同步用例需 Staging 测试环境变量。
- **测试隔离与 CI 踩坑点**：
  - 启用 `DAYNOTE_PROFILE_DIR` 时自动跳过单实例锁与 `HKCU` `.md` 文件关联注册，避免污染宿主机注册表。
  - `DAYNOTE_E2E_AUTH_URL_FILE`（PKCE 授权 URL 捕获）与 WebView2 CDP 调试端口钩子必须严格限定在 `#[cfg(debug_assertions)]`，Release 构建完全剔除。
  - GitHub Actions 的 Windows Runner 默认为 `en-US` 区域，跑中国区 Staging L3 用例时 harness 必须显式覆写 `DAYNOTE_CLOUD_URL`，且 PKCE 授权请求必须携带 `codeChallengeMethod: "S256"`。
- 完整跨仓多端 QA 矩阵与产物归档规范见同级仓 `../DayNote-Cloud/docs/qa-automation.md`。

## 4. 多渠道发版与应用内更新

- **分发渠道与关键标识**：
  - GitHub 远端：`https://github.com/daybreakerx/DayNote.git`（Public）
  - Microsoft Store：MSIX（Product Identity `Daybreaker.DayNote`，Store ID `9P3XSNWM5Q2J`），商店版由 Microsoft Store 托管更新，不走应用内更新器。
  - 应用内更新（NSIS 独立版）：`tauri-plugin-updater` 按设置中的通道动态选源——稳定通道依次请求 R2 `https://releases-note.daybreaker.cn/latest.json` 与 GitHub Releases `latest.json`；测试版通道（`receiveBetaUpdates=true`）依次请求 R2 `beta.json`、`https://daybreakerx.github.io/DayNote/beta.json` 与 R2 `latest.json`。含 `-` 的 SemVer tag（如 `v0.2.7-rc.1`）自动走 GitHub Prerelease 且跳过 MSIX / WinGet / Scoop 与 `gh-pages` 安装包，仅更新 `beta.json`；正式版同步刷新 `latest.json` 与 `beta.json`。minisign 公钥在 `src-tauri/tauri.conf.json`，私钥仅存本地仓外及 GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`（严禁入库）。
- **发版前门禁与紧急开关**：
  - 正式发版流水线前置执行 L2 Mock 与 L3 真 Windows 桌面同步的 Golden 门禁（`@smoke|@golden`），全量回归仅在手动触发或本地按需运行。
  - 如遇非阻断环境故障或紧急热修，可在 `workflow_dispatch` 手动触发发版时开启 `skip_e2e` 紧急开关跳过前置 E2E 门禁（常规 tag 发版禁止跳过）。
- **标准发版流程（执行前必须先征得用户确认）**：
  1. `pnpm bump <x.y.z>` 同步三处版本号（`package.json` / `src-tauri/tauri.conf.json` / `src-tauri/Cargo.toml`），提交并推送至 `origin main`。
  2. 打 `v<x.y.z>` tag 并推送，触发 `.github/workflows/release.yml`：通过 L2+L3 Golden 门禁后校验并构建签名 NSIS `.exe` + `.sig` + `latest.json` 生成 **Draft Release**，同步 `.exe` 到 `gh-pages`，并打包 MSIX Artifact。
  3. 在 GitHub Releases 核对中英双语更新说明（供应用内更新器按语言自动匹配）并点击 **Publish release**，自动触发 `.github/workflows/publish-packages.yml`：
     - 将 Release 正文写回 `latest.json`；
     - 先上传不可变 `.exe`/`.sig` 再发布改写下载 URL 后的 R2 `latest.json`（避免客户端拉到 404）；
     - 计算 SHA256 自动提交更新 `bucket/daynote.json`（Scoop）；
     - 通过 `WINGET_TOKEN` 向 `microsoft/winget-pkgs` 提 PR 更新 WinGet（`Daybreaker.DayNote`）；
     - 自动下载 MSIX Artifact 并连同 Release Notes 提交 Microsoft Store（必要时可通过 `workflow_dispatch` 指定 `target` 单渠道补跑，或用 `sync-msstore-listing.yml` 同步商店文案）。
