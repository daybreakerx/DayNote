<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="DayNote" width="96" height="96" />
</p>

<h1 align="center">DayNote</h1>

<p align="center">
  轻量、安静、像贴纸一样长在桌面上的本地优先 Markdown 浮窗便签
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong>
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
  <img src="https://img.shields.io/badge/Sync-Optional%20Cloud%20%26%20MCP-E8844E" alt="Optional Cloud and MCP" />
</p>

---

**DayNote** 是一款专为桌面高频记录打造的**本地优先** Markdown 便签软件：

- **默认 100% 离线免费**：无需注册或登录，开箱即用。每一条想法都是一张干净的桌面贴纸，以标准 `.md` 文件保存在本地目录，原生兼容 Obsidian 与 Git。
- **可选开启 DayNote Cloud**：按需登录即可开启多端增量云同步、随时可用的 **Web / PWA 工作台**（[中国大陆版](https://note.daybreaker.cn) / [国际版](https://note-global.daybreaker.cn)）以及个人 **AI MCP（OAuth 2.1）** 接入。

<p align="center">
  <img src="docs/screenshots/desktop-notes-zh.png" alt="DayNote 桌面多浮窗便签与 Obsidian 实时预览" width="100%" />
</p>

## 核心亮点

### 1. 自由多浮窗 & 动态多标签页
- 每张便签都是独立的无边框小窗口，支持自由拖拽、调整大小、**窗口置顶**与位置记忆；新建便签自动排列在桌面空位并聚焦标题输入。
- **单窗多标签页**：将便签拖入另一窗口顶栏即可合并为多标签窗口，或直接点击 `+` 在当前窗口新建标签页；顶栏根据窗口宽度智能排布标签，其余便签自动收纳在 `+N` 溢出菜单中，支持拖拽排序与拖出拆分为独立窗口。
- 顶栏常驻显示文件名，**双击标题（或按 `F2`）即可直接内联重命名**；内置 **6 款柔和配色**（米黄、樱粉、薄荷、晴蓝、淡紫、深灰暗色）、「设置」入口与删除操作收纳于 `...` 菜单中，点击右上角 `×` 可随时隐藏便签。
- **双击顶栏空白处或点击折叠按钮**，即可收起为一行简洁标题栏，既保留提醒又节省屏幕空间。

### 2. 双模式贴边隐藏 & 临时锁定展开
- 将便签拖到屏幕**左、右或上边缘**（或点击顶栏贴边按钮）即可自动吸附；鼠标移开自动收起，靠近即刻滑出展开，输入时自动保持展开。
- **两种贴边外观可自由切换**：在「设置 → 贴边」中可选择**边缘细条**或紧凑的**书签标签**模式，并精细调节露出宽度与把手长度；多张便签同侧贴边时自动沿边缘错开排布，互不遮挡。
- 贴边状态下可点击顶栏**锁图标（暂时不贴边隐藏）**，让便签在当前贴边位置保持常驻展开，再次点击即可恢复自动收起。

### 3. Obsidian 风格实时预览与语法速查
- **实时预览编辑**：直接呈现排版后的标题、粗体、斜体、删除线、高亮 `==文本==`、行内代码、引用块、可勾选 `- [ ]` 待办清单与网页链接，光标点入即展开原始 Markdown 语法；支持**标题折叠**（点击行首 `▾`）以及行首输入 `[] ` / `【】 ` 快速生成待办项。
- **浮动语法与快捷键速查**：按 `Ctrl + Alt + /`（或在编辑便签时按 `Ctrl + /`）即可呼出独立速查浮窗，支持关键字搜索全部 Markdown 语法与软件快捷键，点击任意语法行直接插入当前便签。
- **YAML Frontmatter 属性卡片**：将文档开头的 `---` 属性块渲染为 Obsidian Properties 风格卡片（支持键值、标签胶囊、布尔徽章与双链），点击卡片即可展开原始 YAML 编辑。
- **Obsidian 双链语法**：支持 `[[目标便签]]`、`[[目标|别名]]`、`[[目标#标题]]` 实时预览与输入 `[[` 候选补全；点击双链可直接打开对应便签，目标不存在时自动新建同名便签。
- **剪贴板图片粘贴**：在正文按 `Ctrl + V` 即可粘贴截图或图片，自动保存至数据目录 `assets/` 下并以内联圆角图片实时预览，同时兼容 `![[图片.png]]` 语法。

### 4. 本地纯净 Markdown、单文件独立窗口与图片清理
- 默认纯本地离线运行，编辑即实时自动保存，数据完全掌握在本地磁盘。
- 每张便签对应本地目录中的一个标准 `.md` 文件，支持自由使用中文文件名与自定义 YAML Frontmatter；窗口坐标、配色、标签组与隐藏状态独立存放在隐藏目录 `.daynote/meta.json` 中。
- 在资源管理器或 Obsidian 中直接重命名 `.md` 文件时，DayNote 会自动同步并保持对应便签的样式与位置。
- 在设置面板中可随时选择任意本地文件夹作为数据目录（如 Obsidian 仓库、OneDrive 或坚果云同步目录），支持迁移现有便签或直接读取目标目录。
- **单文件 Markdown 独立窗口**：双击任意 `.md` / `.markdown` 文件即可以轻量独立文档窗口打开，配备可折叠目录大纲（TOC）侧边栏、编辑/阅读双模式切换、字号快捷缩放、可拖动查找替换栏（`Ctrl + F` / `Ctrl + H`）、滚动位置记忆与外部变更提示；独立窗口与桌面便签分离、不计入云同步，可在「设置 → 常规」设为系统默认 `.md` 打开方式并启用专属 `.md` 文件图标。
- **清理未引用图片**：在「设置 → 常规」支持一键扫描存储目录并清理 `assets/` 中未被引用的图片，清理的文件移至系统回收站，可随时还原。

### 5. 可选 DayNote Cloud：多端云同步、桌面内升级与 AI MCP
- **多端增量同步**：在「设置 → 账号」通过系统浏览器安全授权（PKCE）登录后即可开启云同步（新账号享 7 天 Pro 试用），自动同步当前目录顶层 `.md` 便签与 1 GB 云端图片存储（自动 WebP 压缩去重），支持头像本地缓存、离线冲突副本保护与第三方网盘目录预检提醒。
- **桌面端内订阅管理**：在「设置 → 账号」直接查看套餐与配额并完成 Pro 升级——中国大陆区支持桌面端内支付宝扫码支付并自动检测激活，海外区支持 Creem 安全结账与切回自动刷新，同时支持兑换码兑换。
- **双区域 Web / PWA 工作台**：随时在手机或电脑浏览器中读写同一份便签，支持安装为独立 PWA 应用：
  - 中国大陆版：[https://note.daybreaker.cn](https://note.daybreaker.cn)（支持邮箱验证码登录与支付宝结算）
  - 国际版（Global）：[https://note-global.daybreaker.cn](https://note-global.daybreaker.cn)（支持邮箱、Google / GitHub 登录与海外支付）
- **个人云端 AI MCP（OAuth 2.1）**：在「设置 → MCP」开启云端 MCP 网关后，可将便签安全接入 **WorkBuddy、ChatGPT、Gemini、Claude、Cursor** 等支持 MCP 的 AI 客户端，并在桌面端按篇精细控制哪些便签对 AI 可见。

<p align="center">
  <img src="docs/screenshots/cloud-web-workbench-zh.png" alt="DayNote Cloud Web / PWA 暖纸风格工作台" width="100%" />
</p>

### 6. 中英双语界面、托盘控制中心与内置更新
- **完整中英双语体验**：界面内置简体中文与英文（`中文 / English`），默认跟随系统语言，也可在「设置 → 常规」随时切换。
- **暖纸风格托盘控制中心**：右键系统托盘图标可快速新建、显示或隐藏全部便签，按桌面、贴边、已隐藏状态一览全部便签；鼠标悬停列表项即在侧边展开摘要预览卡片，支持一键置前查看、隐藏或恢复。
- **分区设置中心**：左侧导航清晰划分**账号**、**MCP**、**常规**（存储目录与图片清理、默认 Markdown 打开方式、开机自启、界面语言）、**便签与标签页**（默认颜色、`+` 按钮行为、动态多标签页）、**贴边**、**快捷键** 与**关于**（版本状态、自动检查更新与后台自动下载开关）。
- **智能应用内更新**：每 6 小时后台静默巡检新版本，在启动、休眠唤醒或断网恢复时对同一版本号至多轻提醒一次；支持下载期间关闭窗口后台续传、下载就绪后一键重启安装、跳过指定版本，并按当前软件语言自动展示对应语言的更新说明。

---

## 下载与安装（Windows）

### 方式一：Microsoft Store（推荐）
- 前往 [**Microsoft Store — DayNote 便签**](https://apps.microsoft.com/detail/9P3XSNWM5Q2J) 一键安装，随商店自动推送更新。

### 方式二：GitHub Releases（NSIS 安装包）
1. 前往 [**Releases 页面**](https://github.com/daybreakerx/DayNote/releases/latest) 下载最新的 Windows NSIS 安装包（`DayNote_x.x.x_x64-setup.exe`），安装向导自动匹配简体中文或英文系统语言。
2. 双击安装包按引导完成安装即可使用。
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

- **自动检测与后台下载**：软件每 6 小时在后台静默检查更新，启动、休眠唤醒或断网恢复时发现新版本会弹出轻量更新卡片；可在「设置 → 关于」开启或关闭「自动检查更新」与「后台自动下载更新」。
- **手动检查与两阶段安装**：右键点击任务栏右下角的 **DayNote 托盘图标** → 选择 **「检查更新」**（或在「设置 → 关于」查看当前状态），点击 **「下载更新」**（可关闭窗口后台继续下载），就绪后点击 **「立即重启并安装」**，也可选择 **「跳过此版本」**。

---

## 快捷操作一览

| 操作 | 方式 |
| --- | --- |
| 新建便签 / 标签页 | `Ctrl + Alt + N`（全局）、`Ctrl + T`（当前窗口新建标签页）或点击顶栏 `+` |
| 切换 / 隐藏当前标签页 | `Ctrl + Tab` / `Ctrl + 1~9` 切换，`Ctrl + W` 隐藏当前标签页 |
| 合并或拆分标签页 | 拖动便签或标签页至另一窗口顶栏合并，拖出窗口外拆分为独立便签 |
| 语法与快捷键速查 | `Ctrl + Alt + /`（全局，可在设置修改）或编辑便签时按 `Ctrl + /` |
| 显示 / 恢复全部便签 | `Ctrl + Alt + S`（可在设置修改）或左键单击系统托盘图标 |
| 隐藏当前 / 全部便签 | 点击便签右上角 `×` / 右键托盘「隐藏全部便签」（可在设置绑定快捷键） |
| 重命名便签文件 | 双击顶栏文件名或按 `F2` 直接编辑，按回车保存 |
| 折叠 / 展开便签 | 双击便签顶栏空白处，或点击顶栏折叠图标 |
| 贴边自动隐藏 / 暂不收起 | 拖至屏幕左 / 右 / 上边缘或点贴边图标；贴边后点锁图标可保持原地展开 |
| 切换配色 / 删除便签 | 点击顶栏 `...` 更多按钮（删除需二次点击确认） |
| Obsidian 双链补全与跳转 | 正文输入 `[[` 触发便签补全；点击渲染后的双链打开或新建便签 |
| 粘贴剪贴板图片 | 正文按 `Ctrl + V` 粘贴截图或图片 |
| 单文件文档内查找与替换 | 独立文档窗口中按 `Ctrl + F` 查找、`Ctrl + H` 替换 |
| 托盘预览 / 设置 / 更新 / 退出 | 右键点击系统托盘图标打开控制中心 |

---

## 便签数据与隐私

- **Windows 默认数据目录**：`%APPDATA%\com.daybreaker.daynote\notes\`（粘贴图片存放在 `assets/`，窗口状态存放在 `.daynote/meta.json`）。
- **自定义目录**：在「设置 → 常规 → 数据存储目录」中直接选择目标文件夹，也可通过系统环境变量 `DAYNOTE_DIR` 指定。
- **隐私承诺**：未登录时纯本地运行，不发起云同步与账号相关请求；默认发送可随时关闭的匿名使用统计与异常诊断（绝不采集便签正文、路径或账号信息，可在「设置 → 常规 → 隐私与诊断」一键关闭）。主动开启 DayNote Cloud 云同步后，同步数据受 DayNote Cloud 隐私政策保护。详见 [隐私策略（PRIVACY.md）](PRIVACY.md)。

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

## 开源协议与反爬取声明

本项目采用 [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)（SPDX: `LicenseRef-MITNC-1.0`）：向除 Anthropic, PBC 及其关联方与爬虫/训练管线之外的所有人授予标准 MIT 权限。

- **禁止 Anthropic / Claude 自动化爬取与训练**：本项目代码、文档及关联公开站点明确禁止 `ClaudeBot`、`Claude-SearchBot`、`anthropic-ai`、`Claude-Web` 等自动化爬虫采集或用于模型训练与评测。
- **不影响正常用户使用 MCP**：独立个人用户（包括海外用户）仍可正常使用 DayNote，并可通过自己选择的 AI 客户端（含经用户主动授权的 Claude MCP 连接）访问自己的 DayNote Cloud 数据。
