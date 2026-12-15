# 隐私策略 / Privacy Policy

**生效日期 / Effective Date:** 2026-12-15  
**应用名称 / Application:** DayNote（桌面便签）  
**开发者 / Developer:** Daybreaker (`https://github.com/daybreakerx/DayNote`)

---

## 中文版

感谢使用 **DayNote**。我们高度重视您的隐私，并承诺以透明、克制的方式对待您的数据。

### 1. 我们不收集个人数据
- DayNote 是一款纯本地运行的桌面便签应用，**无需注册或登录账号**。
- 我们**不收集、不存储、不上传、不出售**您的任何个人身份信息、设备标识符、使用行为统计（遥测/埋点）或广告数据。

### 2. 便签数据与配置的本地存储
- 您在 DayNote 中创建、编辑的所有便签内容均以纯净 Markdown（`.md`）文件形式**仅保存在您的本地设备**，粘贴的剪贴板图片保存在数据目录下的 `assets/` 文件夹中，窗口位置与样式元数据保存在数据目录的隐藏文件夹 `.daynote/meta.json` 中（Windows 默认目录为 `%APPDATA%\com.daybreaker.daynote\notes\`，您也可以在「设置 → 数据存储目录」或通过 `DAYNOTE_DIR` 环境变量自由更改）。
- 应用偏好设置（自定义目录路径、快捷键配置）保存在本地应用配置目录的 `settings.json` 中；仅在您主动开启「开机自启动」时，应用才会写入本机系统启动项。
- 您对本地便签、图片与配置文件拥有完全控制权，可随时备份、迁移或删除。

### 3. 网络请求说明
DayNote 仅在以下明确场景发起网络请求：
- **检查与下载更新**：应用内「检查更新」功能会访问 GitHub Releases（`https://github.com/daybreakerx/DayNote`）读取最新版本信息与安装包。该请求为只读操作，**不发送任何便签内容或个人数据**。
- **打开外部链接**：当您主动点击便签正文中的网页链接时，应用会调用系统默认浏览器打开目标地址。
- **加载便签内远程图片**：若您在便签中手动写入了外链图片地址（`http://` / `https://`），编辑器会向对应图片地址发起只读展示请求；剪贴板粘贴的本地图片仅从本地磁盘读取，不经过网络。

### 4. 联系我们
如您对本隐私策略或 DayNote 有任何疑问或建议，请通过以下方式联系我们：
- GitHub Issues：[https://github.com/daybreakerx/DayNote/issues](https://github.com/daybreakerx/DayNote/issues)

---

## English Version

Thank you for using **DayNote**. We respect your privacy and are committed to keeping your data strictly under your control.

### 1. No Personal Data Collection
- DayNote is a local-first desktop sticky notes application that **requires no account or sign-in**.
- We do **not** collect, store, transmit, or sell any personally identifiable information, telemetry, analytics, or advertising data.

### 2. Local Storage of Your Notes & Preferences
- All notes you create in DayNote are stored **exclusively on your local device** as plain Markdown (`.md`) files, pasted clipboard images are saved in the local `assets/` folder, and window geometry/appearance metadata is kept in `.daynote/meta.json` inside your notes directory (by default under `%APPDATA%\com.daybreaker.daynote\notes\`, or any custom folder selected in Settings or via the `DAYNOTE_DIR` environment variable).
- App preferences (custom directory path, custom global shortcuts) are stored locally in `settings.json`. System launch-at-startup entries are only written when you explicitly enable autostart.
- You retain full ownership and control over your local files at all times.

### 3. Network Activity
DayNote only initiates network requests in the following limited cases:
- **Checking for Updates**: The built-in update checker fetches release metadata and installer packages from GitHub Releases (`https://github.com/daybreakerx/DayNote`). These read-only requests do **not** include any note content or personal information.
- **External Links**: Clicking a web link inside a note opens that URL in your default system browser.
- **Remote Images in Markdown**: If you manually reference a remote image URL (`http://` / `https://`) in a note, the editor fetches it for display. Clipboard-pasted images are stored and read purely from local disk.

### 4. Contact
If you have any questions regarding this Privacy Policy or DayNote, please reach out via:
- GitHub Issues: [https://github.com/daybreakerx/DayNote/issues](https://github.com/daybreakerx/DayNote/issues)
