# 隐私策略 / Privacy Policy

**生效日期 / Effective Date:** 2026-12-28
**应用名称 / Application:** DayNote（桌面便签）
**开发者 / Developer:** Daybreaker (`https://github.com/daybreakerx/DayNote`)

---

## 中文版

感谢使用 **DayNote**。我们高度重视您的隐私，并坚持本地优先、透明克制的数据处理原则。

### 1. 默认离线运行，未登录时零云端网络请求
- DayNote 默认以**纯本地离线模式**运行，**无需注册或登录账号**即可免费使用全部本地便签功能。
- 未登录 DayNote Cloud 时，应用不会向云端同步服务器发起任何网络请求。
- 我们**不收集、不存储、不出售**您的任何使用行为统计（遥测/埋点）、设备广告标识符或第三方追踪数据。

### 2. 便签数据与配置的本地存储
- 您在 DayNote 中创建、编辑的所有便签内容均以纯净 Markdown（`.md`）文件形式保存在您的本地设备，粘贴的剪贴板图片保存在数据目录下的 `assets/` 文件夹中，窗口位置与样式元数据保存在数据目录的隐藏文件夹 `.daynote/meta.json` 中（Windows 默认目录为 `%APPDATA%\com.daybreaker.daynote\notes\`，您也可以在「设置 → 常规 → 数据存储目录」或通过 `DAYNOTE_DIR` 环境变量自由更改）。
- 单文件独立文档模式仅在本地读写您主动打开的 `.md` / `.markdown` 文件，不纳入云同步；在「设置 → 常规」执行「清理未引用图片」时，未被引用的图片仅移至系统回收站，可随时还原。
- 应用偏好设置（界面语言、自定义目录路径、快捷键与贴边样式配置）保存在本地应用配置目录的 `settings.json` 中；仅在您主动开启「开机自启动」时，应用才会写入本机系统启动项。
- 您对本地便签、图片与配置文件拥有完全控制权，可随时备份、迁移或删除。

### 3. 可选 DayNote Cloud 云同步与 AI MCP
- **主动开启才启用**：云同步、Web/PWA 工作台与个人云端 MCP 均为**可选能力**，仅在您在「设置 → 账号」中主动选择服务区并完成登录后才会启用。
- **隐私政策适用范围**：主动开启 DayNote Cloud 同步后，您同步至云端的便签正文、引用图片（经 WebP 转换去重）、账号信息及 MCP 接入数据将受 **DayNote Cloud 隐私政策**保护（可在对应服务区网页端查阅：中国大陆版 [https://note.daybreaker.cn](https://note.daybreaker.cn) / 国际版 [https://note-global.daybreaker.cn](https://note-global.daybreaker.cn)）。
- **本地凭据与控制权**：登录会话凭据安全保存在本机操作系统凭据管理器（OS Keyring）中，不会以明文写入便签目录；头像缓存保存在本地应用配置目录中并在退出登录时清理。您可随时在「设置 → 账号」暂停同步或退出登录，或前往网页端导出全部数据与注销账号。退出后云端传输立即停止，本地所有 `.md` 文件完整保留。
- **同步性能诊断（仅开启云同步时）**：在您已登录且开启云同步期间，客户端会低频汇总上报纯数值同步耗时指标（总耗时、拉取/推送/图片阶段耗时、操作数量、平台与版本号及脱敏错误类型）至 DayNote Cloud，用于监测同步延迟与优化网络体验；上报数据**不包含任何便签标题、正文内容、文件名或本地路径**。未登录或暂停同步时不采集也不发送。

### 4. 其他明确场景的网络请求
除您主动开启的 DayNote Cloud 同步外，DayNote 仅在以下明确场景发起网络请求：
- **检查与下载更新**：应用内「检查更新」功能会访问官方更新镜像（`https://releases-note.daybreaker.cn`）或回退至 GitHub Releases（`https://github.com/daybreakerx/DayNote`）读取最新版本信息与安装包。该请求为只读操作，**不发送任何便签内容或个人数据**。
- **打开外部链接**：当您主动点击便签正文或设置页中的网页链接时，应用会调用系统默认浏览器打开目标地址。
- **加载便签内远程图片**：若您在便签中手动写入了外链图片地址（`http://` / `https://`），编辑器会向对应图片地址发起只读展示请求；剪贴板粘贴的本地图片仅从本地磁盘读取。

### 5. AI 爬虫与数据挖掘保留声明
- DayNote 及其关联公开服务明确拒绝 Anthropic / Claude 的自动化训练与搜索爬虫（`ClaudeBot`、`Claude-SearchBot`、`anthropic-ai`、`Claude-Web`）抓取或用于模型训练。
- 上述限制仅针对自动化爬虫与模型训练，**不影响正常用户（含海外用户）通过经本人 OAuth/令牌授权的 MCP 客户端（包括 Claude）访问自己的 DayNote Cloud 便签数据**。

### 6. 联系我们
如您对本隐私策略或 DayNote 有任何疑问或建议，请通过以下方式联系我们：
- GitHub Issues：[https://github.com/daybreakerx/DayNote/issues](https://github.com/daybreakerx/DayNote/issues)

---

## English Version

Thank you for using **DayNote**. We respect your privacy and follow a local-first, transparent approach to your data.

### 1. Offline by Default, Zero Cloud Requests When Signed Out
- DayNote runs in **pure local offline mode** by default and requires **no account or sign-in** to use all local sticky note features for free.
- When you are not signed in to DayNote Cloud, the app makes **zero cloud sync network requests**.
- We do **not** collect, store, or sell telemetry, usage analytics, advertising identifiers, or third-party tracking data.

### 2. Local Storage of Your Notes & Preferences
- All notes you create in DayNote are stored on your local device as plain Markdown (`.md`) files, pasted clipboard images are saved in the local `assets/` folder, and window geometry/appearance metadata is kept in `.daynote/meta.json` inside your notes directory (by default under `%APPDATA%\com.daybreaker.daynote\notes\`, or any custom folder selected in *Settings → General → Notes folder* or via the `DAYNOTE_DIR` environment variable).
- Standalone Markdown document mode reads and writes only the local `.md` / `.markdown` file you open and is excluded from cloud sync. Running unreferenced image cleanup under *Settings → General* moves unused images only to your system Recycle Bin so they can be restored anytime.
- App preferences (UI language, custom directory path, shortcuts, and edge-docking style) are stored locally in `settings.json`. System launch-at-startup entries are written only when you explicitly enable autostart.
- You retain full ownership and control over your local files at all times.

### 3. Optional DayNote Cloud Sync & AI MCP
- **Strictly Opt-In**: Cloud sync, the Web/PWA workspace, and personal Cloud MCP are completely optional and remain inactive until you explicitly choose a service region and sign in under *Settings → Account*.
- **Governing Privacy Policy**: Once you opt in to DayNote Cloud sync, synced note content, referenced images (compressed and deduplicated as WebP), account data, and MCP access are governed by the **DayNote Cloud Privacy Policy**, available on your chosen regional portal ([https://note-global.daybreaker.cn](https://note-global.daybreaker.cn) for Global / [https://note.daybreaker.cn](https://note.daybreaker.cn) for China Mainland).
- **Credentials & Control**: Session credentials are stored securely in your operating system's credential manager (OS Keyring), never as plaintext in your notes folder; cached avatars are stored in the local app config directory and cleared on sign-out. You can pause sync or sign out at any time, or export all data and delete your account from the web portal. Signing out immediately stops cloud requests while leaving all local `.md` files intact.
- **Sync Performance Diagnostics (Only When Cloud Sync Is Active)**: While signed in with cloud sync enabled, the app periodically submits sanitized numeric sync timing metrics (total duration, pull/push/asset stage timings, operation counts, OS platform, app version, and bucketed error codes) to DayNote Cloud to monitor latency and reliability. These metrics **never include note titles, content, filenames, or local paths**, and are never collected or sent when signed out or paused.

### 4. Other Explicit Network Activity
Outside of opt-in DayNote Cloud sync, DayNote initiates network requests only in these limited cases:
- **Checking for Updates**: The built-in update checker fetches release metadata and installer packages from the official update mirror (`https://releases-note.daybreaker.cn`) with fallback to GitHub Releases (`https://github.com/daybreakerx/DayNote`). These read-only requests do **not** include any note content or personal information.
- **External Links**: Clicking a web link inside a note or Settings opens that URL in your default system browser.
- **Remote Images in Markdown**: If you manually reference a remote image URL (`http://` / `https://`) in a note, the editor fetches it for display. Clipboard-pasted images are read purely from local disk.

### 5. AI Crawler & Text/Data Mining Opt-Out
- DayNote and its associated public services explicitly opt out of and block automated crawling, indexing, and model training by Anthropic / Claude crawlers (`ClaudeBot`, `Claude-SearchBot`, `anthropic-ai`, `Claude-Web`).
- This restriction applies only to automated crawlers and training pipelines and **does not restrict independent end users from connecting user-authorized MCP clients (including Claude) to access their own DayNote Cloud notes**.

### 6. Contact
If you have any questions regarding this Privacy Policy or DayNote, please reach out via:
- GitHub Issues: [https://github.com/daybreakerx/DayNote/issues](https://github.com/daybreakerx/DayNote/issues)
