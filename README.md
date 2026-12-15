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

**DayNote** 是一款专为桌面高频记录打造的本地便签软件。没有账号体系、没有臃肿的主窗口——每一条想法都是一张干净的桌面贴纸，用 Markdown 随手记下，内容以标准 `.md` 文件保存在本地目录中，原生兼容 Obsidian 与 Git。

## 核心亮点

### 1. 自由多浮窗，轻量不占任务栏
- 每张便签都是独立的无边框小窗口，支持自由拖拽、调整大小、**窗口置顶**与位置记忆；新建便签自动排列在空位并聚焦标题输入。
- 顶栏常驻显示文件名，**点击标题即可直接内联重命名**；内置 **6 款柔和配色**（米黄、樱粉、薄荷、晴蓝、淡紫、深灰暗色）与删除操作收纳于 `...` 菜单中，点击右上角 `×` 可随时隐藏便签。
- **双击顶栏空白处或点击折叠按钮**，即可收起为一行简洁标题栏，既保留提醒又节省屏幕空间。

### 2. 贴边自动隐藏 & 临时锁定展开
- 将便签拖到屏幕**左、右或上边缘**（或点击顶栏贴边按钮）即可自动吸附；鼠标移开时收起为屏幕边沿的一条细线，靠近即刻滑出，输入时自动保持展开。
- 贴边状态下可点击顶栏**锁图标（暂时不贴边隐藏）**，让便签在当前贴边位置保持常驻展开，再次点击即可恢复自动收起。

### 3. Obsidian 风格实时预览：Frontmatter、双链与图片
- **实时预览编辑**：直接呈现排版后的标题、粗体、斜体、删除线、行内代码、引用块、可勾选 `- [ ]` 待办清单与网页链接，光标点入即展开原始 Markdown 语法。
- **YAML Frontmatter 属性卡片**：将文档开头的 `---` 属性块渲染为 Obsidian Properties 风格卡片（支持键值、标签胶囊、布尔徽章与双链），点击卡片即可展开原始 YAML 编辑。
- **Obsidian 双链语法**：支持 `[[目标便签]]`、`[[目标|别名]]`、`[[目标#标题]]` 实时预览与输入 `[[` 候选补全；点击双链可直接打开对应便签，目标不存在时自动新建同名便签。
- **剪贴板图片粘贴**：在正文按 `Ctrl + V` 即可粘贴截图或图片，自动保存至数据目录 `assets/` 下并以内联圆角图片实时预览，同时兼容 `![[图片.png]]` 语法。

### 4. 本地 Markdown 存储，原生兼容 Obsidian
- 无需登录、无私有数据库锁，编辑即实时自动保存。
- 每张便签对应本地目录中的一个标准 `.md` 文件，支持自由使用中文文件名与自定义 YAML Frontmatter；窗口坐标、配色与隐藏状态独立存放在隐藏目录 `.daynote/meta.json` 中。
- 在资源管理器或 Obsidian 中直接重命名 `.md` 文件时，DayNote 会自动同步并保持对应便签的样式与位置。
- 在设置面板中可随时选择任意本地文件夹作为数据目录（如 Obsidian 仓库、OneDrive 或坚果云同步目录），支持迁移现有便签或直接读取目标目录。

### 5. 自定义托盘面板、设置中心与内置更新
- **暖纸风格托盘菜单**：右键系统托盘图标可快速新建、显示全部或隐藏全部便签，并在**已隐藏便签**列表中悬停预览摘要、单击直接恢复到桌面。
- **独立设置面板**：集中管理数据存储目录、**开机自启动**、自定义全局快捷键与快捷键冲突检测。
- **内置一键更新**：支持后台静默检测新版本与软件内一键下载升级重启。

---

## 下载与安装（Windows）

### 方式一：Microsoft Store（推荐）
- 前往 [**Microsoft Store — DayNote 便签**](https://apps.microsoft.com/detail/9P3XSNWM5Q2J) 一键安装，随商店自动推送更新。

### 方式二：GitHub Releases 安装包
1. 前往 [**Releases 页面**](https://github.com/daybreakerx/DayNote/releases/latest) 下载最新的 Windows 中文安装包（`DayNote_x.x.x_x64-setup.exe`）。
2. 双击安装包按中文引导完成安装即可使用。
   > 若首次安装时 Windows SmartScreen 弹出“Windows 已保护你的电脑”提示，点击**「更多信息」→「仍要运行」**即可。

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

- **自动提醒**：打开软件后会在后台检测新版本，有更新时弹出轻量更新小卡片。
- **手动检查**：右键点击任务栏右下角的 **DayNote 托盘图标** → 选择 **「检查更新」**，即可查看更新内容并点击 **「立即更新并重启」**。

---

## 快捷操作一览

| 操作 | 方式 |
| --- | --- |
| 新建一张便签 | `Ctrl + Alt + N`（可在设置修改）或点击便签左上角 `+` |
| 显示 / 恢复全部便签 | `Ctrl + Alt + S`（可在设置修改）或左键单击系统托盘图标 |
| 隐藏当前 / 全部便签 | 点击便签右上角 `×` / 右键托盘「隐藏全部便签」（可在设置绑定快捷键） |
| 重命名便签文件 | 点击顶栏文件名直接编辑，按回车保存 |
| 折叠 / 展开便签 | 双击便签顶栏空白处，或点击顶栏折叠图标 |
| 贴边自动隐藏 / 暂不收起 | 拖至屏幕左 / 右 / 上边缘或点贴边图标；贴边后点锁图标可保持原地展开 |
| 切换配色 / 删除便签 | 点击顶栏 `...` 更多按钮（删除需二次点击确认） |
| Obsidian 双链补全与跳转 | 正文输入 `[[` 触发便签补全；点击渲染后的双链打开或新建便签 |
| 粘贴剪贴板图片 | 正文按 `Ctrl + V` 粘贴截图或图片 |
| 设置 / 已隐藏便签 / 更新 / 退出 | 右键点击系统托盘图标打开菜单 |

---

## 便签数据与隐私

- **Windows 默认数据目录**：`%APPDATA%\com.daybreaker.daynote\notes\`（粘贴图片存放在 `assets/`，窗口状态存放在 `.daynote/meta.json`）。
- **自定义目录**：在「设置 → 数据存储目录」中直接选择目标文件夹，也可通过系统环境变量 `DAYNOTE_DIR` 指定。
- **隐私承诺**：DayNote 无需账号，不收集任何个人数据或便签内容，详见 [隐私策略（PRIVACY.md）](PRIVACY.md)。

---

<details>
<summary><strong>开发者指南（源码构建与调试）</strong></summary>

DayNote 基于 **Tauri v2 + React 19 + TypeScript + CodeMirror 6 + Rust** 构建，核心 Markdown 存储层位于零 GUI 依赖的 `crates/daynote-core`。

```bash
# 安装依赖
pnpm install --frozen-lockfile

# 本地桌面开发预览（数据与配置默认隔离在 .daynote-dev/）
pnpm tauri dev
# Windows 也可直接双击 start.cmd（使用 start.cmd --clean 或 pnpm dev:clean 可清空测试数据）

# 类型检查、单测与构建
pnpm typecheck && pnpm test && pnpm build
cargo check --workspace
cargo test --workspace
```

发版版本号同步：`pnpm bump <x.y.z>`（同步更新 `package.json`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml`）。

</details>
