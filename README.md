<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="DayNote" width="96" height="96" />
</p>

<h1 align="center">DayNote</h1>

<p align="center">
  轻量、安静、像贴纸一样长在桌面上的本地 Markdown 浮窗便签
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P3XSNWM5Q2J">
    <img src="https://img.shields.io/badge/Microsoft%20Store-DayNote%20%E4%BE%BF%E7%AD%BE-0078D4?logo=windows" alt="Microsoft Store" />
  </a>
  <a href="https://github.com/daybreakerx/DayNote/releases/latest">
    <img src="https://img.shields.io/github/v/release/daybreakerx/DayNote?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=E8844E" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-23201A" alt="Windows" />
  <img src="https://img.shields.io/badge/Storage-Local%20Markdown-7A725A" alt="Local Markdown" />
</p>

---

**DayNote** 是一款专为桌面高频记录打造的本地便签软件。没有复杂的账号体系、没有臃肿的主窗口——每一条想法都是一张干净的桌面贴纸，用 Markdown 随手记下，所有内容都以纯 `.md` 文件保存在你的电脑本地。

## 核心亮点

### 1. 自由多浮窗，不占任务栏
- 每张便签都是独立的无边框小窗口，支持自由拖拽、调整大小、**置顶固定**与记忆上次位置。
- 内置 **6 款柔和配色**（米黄、樱粉、薄荷、晴蓝、淡紫、深灰暗色），不同事务一眼区分。
- **双击顶栏或点击折叠按钮**，即可收起为一行简洁标题，既保留提醒又不挡视线。

### 2. 贴边自动隐藏，随用随出
- 将便签拖到屏幕**左、右或上边缘**（或点击顶栏贴边按钮），便签会自动吸附。
- 鼠标移开时安静收起成屏幕边沿的一条细线，鼠标靠近即刻滑出；打字时自动保持展开，绝不打断思路。

### 3. 所见即所得的 Markdown 实时预览
- 采用类似 **Obsidian Live Preview** 的编辑体验：平时直接看到排版好的标题、粗体、斜体、删除线、行内代码、引用块与链接。
- 支持可直接点击勾选的 `- [ ]` 待办清单，点击链接可直接用默认浏览器打开。
- 光标点入任意一行即展开原始 Markdown 语法，移开后自动恢复美观渲染。

### 4. 本地 `.md` 文件存储，数据完全属于你
- 无需登录、无云端绑定、无私有数据库锁，编辑即实时自动保存。
- 每张便签都是你电脑上的一个标准 `.md` 文件（顶部 YAML Frontmatter 记录窗口位置与配色，正文为纯 Markdown），天然兼容 **Obsidian**、**Typora**、**VS Code** 或任意网盘 / Git 同步。

### 5. 轻巧常驻与内置一键更新
- 常驻系统托盘，随手一按快捷键即可新建或唤出全部便签。
- 支持软件内自动检查更新与**一键下载升级重启**，升级过程不会影响你的任何本地便签数据。

---

## 下载与安装（Windows）

### 方式一：Microsoft Store（推荐）
- 前往 [**Microsoft Store — DayNote 便签**](https://apps.microsoft.com/detail/9P3XSNWM5Q2J) 一键安装（微软官方签名、零安全弹窗警告，随商店自动推送更新）。
  > 注：新版本审核通过后即可在商店直接获取。

### 方式二：GitHub Releases 安装包
1. 前往 [**Releases 页面**](https://github.com/daybreakerx/DayNote/releases/latest) 下载最新的 Windows 安装包（`DayNote_x.x.x_x64-setup.exe`）。
2. 双击安装包按提示完成安装即可使用。
   > 若首次安装时 Windows SmartScreen 弹出“Windows 已保护你的电脑”提示，点击**「更多信息」→「仍要运行」**即可（后续应用内一键更新不受影响）。

### 方式三：使用 WinGet 安装
```powershell
winget install Daybreaker.DayNote
```

### 方式四：使用 Scoop 安装
```powershell
scoop bucket add daynote https://github.com/daybreakerx/DayNote
scoop install daynote/daynote
```

### 如何更新到最新版

- **自动提醒**：打开软件后会在后台静默检测新版本，有更新时自动弹出轻量更新小卡片。
- **手动检查**：右键点击任务栏右下角的 **DayNote 托盘图标** → 选择 **「检查更新」**，即可查看更新内容并点击 **「立即更新并重启」**。

---

## 快捷操作一览

| 操作 | 方式 |
| --- | --- |
| 新建一张便签 | `Ctrl + Alt + N` 或点击便签左上角 `+` |
| 显示 / 唤出全部便签 | `Ctrl + Alt + S` 或左键单击系统托盘图标 |
| 折叠 / 展开便签 | 双击便签顶栏，或点击顶栏折叠图标 |
| 贴边自动隐藏 | 拖至屏幕左 / 右 / 上边缘，或点击顶栏贴边图标 |
| 切换便签配色 | 点击顶栏调色盘图标 |
| 窗口置顶 | 点击顶栏图钉图标 |
| 删除便签 | 点击顶栏删除图标后再次点击「确认」（防误删） |
| 检查更新 / 退出软件 | 右键点击系统托盘图标 |

---

## 便签数据与隐私

- **Windows 默认数据目录**：`%APPDATA%\com.daybreaker.daynote\notes\`
- **自定义目录**：如需将便签存放在 Obsidian 仓库或同步网盘目录中，可设置系统环境变量 `DAYNOTE_DIR` 指向目标文件夹后重启 DayNote。
- **隐私承诺**：DayNote 不需要账号、不收集任何个人数据或便签内容，详见 [隐私策略（PRIVACY.md）](PRIVACY.md)。

---

<details>
<summary><strong>开发者指南（源码构建与调试）</strong></summary>

DayNote 基于 **Tauri v2 + React 19 + TypeScript + CodeMirror 6 + Rust** 构建，核心 Markdown 存储层沉淀在零 GUI 依赖的 `crates/daynote-core`。

```bash
# 安装依赖
pnpm install --frozen-lockfile

# 本地桌面开发预览
pnpm tauri dev

# 类型检查、单测与构建
pnpm typecheck && pnpm test && pnpm build
cargo test --workspace
```

发版版本号同步：`pnpm bump 0.2.0`（同步更新 `package.json`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml`）。

</details>
