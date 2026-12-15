<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="DayNote" width="96" height="96" />
</p>

<h1 align="center">DayNote</h1>

<p align="center">
  轻量、安静、像贴纸一样长在桌面上的本地纯净 Markdown 浮窗便签
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P3XSNWM5Q2J">
    <img src="https://img.shields.io/badge/Microsoft%20Store-DayNote%20%E4%BE%BF%E7%AD%BE-0078D4?logo=windows" alt="Microsoft Store" />
  </a>
  <a href="https://github.com/daybreakerx/DayNote/releases/latest">
    <img src="https://img.shields.io/github/v/release/daybreakerx/DayNote?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=E8844E" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-23201A" alt="Windows" />
  <img src="https://img.shields.io/badge/Storage-Pure%20Markdown-7A725A" alt="Pure Markdown" />
</p>

---

**DayNote** 是一款专为桌面高频记录打造的本地便签软件。没有复杂的账号体系、没有臃肿的主窗口——每一条想法都是一张干净的桌面贴纸，用 Markdown 随手记下，所有内容都以**零污染的纯净 `.md` 文件**保存在你的电脑本地，天然兼容 Obsidian 与 Git。

## 核心亮点

### 1. 自由多浮窗，清爽不占任务栏
- 每张便签都是独立的无边框小窗口，支持自由拖拽、调整大小、**窗口置顶**与记忆位置；新建便签自动避开置顶便签遮挡与边缘吸附区，并自动聚焦标题输入。
- 顶栏常驻显示文件名，**点击标题即可直接内联重命名**本地 `.md` 文件；内置 **6 款柔和配色**（米黄、樱粉、薄荷、晴蓝、淡紫、深灰暗色），收纳于 `...` 更多菜单中，右上角 `×` 可随时隐藏便签（保留文件不丢失）。
- **双击顶栏空白处或点击折叠按钮**，即可收起为一行简洁标题栏，既保留提醒又不挡视线。

### 2. 贴边自动隐藏 & 临时锁定展开
- 将便签拖到屏幕**左、右或上边缘**（或点击顶栏贴边按钮），便签会自动吸附；鼠标移开时安静收起成屏幕边沿的一条细线，靠近即刻滑出，打字时自动保持展开。
- 已贴边状态下，可点击顶栏**锁图标（暂时不贴边隐藏）**：便签保持原地不动且失焦不自动收起，再次点击即可恢复自动隐藏。

### 3. Obsidian 风格实时预览：Frontmatter、双链与剪贴板贴图
- **所见即所得实时预览**：平时直接呈现排版好的标题、粗体、斜体、删除线、行内代码、引用块、可点击勾选的 `- [ ]` 待办清单与外部链接，光标点入即展开原始语法。
- **YAML Frontmatter 属性卡片**：自动将文档开头的 `---` 属性块渲染为 Obsidian Properties 风格卡片（支持普通键值、标签胶囊、布尔状态与双链），点击卡片或移入光标立即展开原始 YAML 编辑。
- **Obsidian 双链语法**：完整支持 `[[目标便签]]`、`[[目标|别名]]`、`[[目标#标题]]` 实时预览与输入 `[[` 自动补全；点击双链可直接打开已有便签（含自动恢复已隐藏/贴边便签），目标不存在时自动新建同名便签。
- **剪贴板图片粘贴**：在正文直接按 `Ctrl + V` 粘贴截图或图片，自动保存至数据目录 `assets/` 下并插入标准 `![](assets/...)` 语法，支持内联圆角预览（同时兼容渲染 Obsidian 的 `![[图片.png]]`）。

### 4. 纯净本地 `.md` 存储，彻底解耦 Frontmatter
- 无需登录、无云端绑定、无私有数据库锁，编辑即原子写盘实时保存。
- **零污染架构**：窗口坐标、配色、置顶、隐藏状态独立存储于隐藏目录 `.daynote/meta.json`，`.md` 文件 100% 保持纯净，不向文件内写入任何软件私有字段，完整保留你自己的 YAML Frontmatter。
- **三层文件重命名追踪**：即便你在资源管理器或 Obsidian 中手动重命名 `.md` 文件（支持中文与空格文件名），DayNote 也能通过**实时目录监听 + 系统 FileId + 正文内容哈希**自动追踪并继承原有便签样式与位置。
- **一键切换数据目录**：在设置面板中可直接选择任意本地目录（如 Obsidian 仓库、OneDrive / 坚果云同步文件夹），支持「迁移现有便签」或「仅切换目录」两种模式且无需重启。

### 5. 定制托盘面板、完整设置中心与一键更新
- **自定义暖纸托盘菜单**：右键托盘图标弹出圆角菜单，支持新建、显示全部、隐藏全部便签，并提供**已隐藏便签列表**（悬停固定预览区查看摘要，单击直接恢复到桌面）。
- **独立设置面板**：集中管理数据存储目录、**开机自启动**（兼容桌面安装版与 Microsoft Store MSIX 版）、全局快捷键录制及应用内/系统级两级冲突检测。
- **简体中文安装向导 & 应用内一键更新**：支持后台静默检测更新与软件内一键下载升级重启，升级全程完整保留本地数据。

---

## 下载与安装（Windows）

### 方式一：Microsoft Store（推荐）
- 前往 [**Microsoft Store — DayNote 便签**](https://apps.microsoft.com/detail/9P3XSNWM5Q2J) 一键安装（微软官方签名、零安全弹窗警告，随商店自动推送更新）。
  > 注：新版本审核通过后即可在商店直接获取。

### 方式二：GitHub Releases 安装包
1. 前往 [**Releases 页面**](https://github.com/daybreakerx/DayNote/releases/latest) 下载最新的 Windows 中文安装包（`DayNote_x.x.x_x64-setup.exe`）。
2. 双击安装包按中文引导完成安装即可使用（默认当前用户免提权安装）。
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
| 新建一张便签 | `Ctrl + Alt + N`（可在设置修改）或点击便签左上角 `+` |
| 显示 / 恢复全部便签 | `Ctrl + Alt + S`（可在设置修改）或左键单击系统托盘图标 |
| 隐藏当前 / 全部便签 | 点击便签右上角 `×` / 右键托盘「隐藏全部便签」（可在设置绑定快捷键） |
| 重命名便签文件 | 点击顶栏文件名直接编辑，按回车保存（同步重命名 `.md` 文件） |
| 折叠 / 展开便签 | 双击便签顶栏空白处，或点击顶栏折叠图标 |
| 贴边自动隐藏 / 暂不收起 | 拖至屏幕左 / 右 / 上边缘或点贴边图标；贴边后点锁图标可原地保持展开 |
| 切换配色 / 删除便签 | 点击顶栏 `...` 更多按钮（删除需二次点击确认防误删） |
| Obsidian 双链补全与跳转 | 正文输入 `[[` 触发便签补全；点击渲染后的双链直接打开或自动新建便签 |
| 粘贴剪贴板图片 | 正文按 `Ctrl + V` 粘贴截图/图片（自动保存至 `assets/` 并实时预览） |
| 设置 / 已隐藏便签 / 更新 / 退出 | 右键点击系统托盘图标打开自定义菜单 |

---

## 便签数据与隐私

- **Windows 默认数据目录**：`%APPDATA%\com.daybreaker.daynote\notes\`（粘贴图片保存于其下 `assets/`，窗口元数据保存于隐藏目录 `.daynote/meta.json`）。
- **自定义目录**：右键托盘 → **「设置」→「数据存储目录」** 即可图形化切换任意文件夹（支持迁移旧便签或直接挂载 Obsidian 仓库）；同样支持设置系统环境变量 `DAYNOTE_DIR` 覆盖。
- **隐私承诺**：DayNote 不需要账号、不收集任何个人数据或便签内容，详见 [隐私策略（PRIVACY.md）](PRIVACY.md)。

---

<details>
<summary><strong>开发者指南（源码构建与调试）</strong></summary>

DayNote 基于 **Tauri v2 + React 19 + TypeScript + CodeMirror 6 + Rust** 构建，核心纯净 Markdown 存储与重命名追踪层沉淀在零 GUI 依赖的 `crates/daynote-core`。

```bash
# 安装依赖
pnpm install --frozen-lockfile

# 本地桌面开发预览（自动隔离数据与配置至 .daynote-dev/，不触碰正式用户数据与系统自启注册表）
pnpm tauri dev
# Windows 也可直接双击根目录 start.cmd（传入 start.cmd --clean 或运行 pnpm dev:clean 可清空测试数据）

# 类型检查、单测与构建
pnpm typecheck && pnpm test && pnpm build
cargo check --workspace
cargo test --workspace
```

发版版本号同步：`pnpm bump <x.y.z>`（同步更新 `package.json`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml`）。

</details>
