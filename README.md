# DayNote

基于 **Tauri v2 + React 19 + CodeMirror 6** 的轻量级本地桌面多浮窗便签软件。

## 核心特性

- **桌面多浮窗自由贴纸**：每条便签拥有独立无边框浮窗，支持自由拖拽、缩放、置顶、折叠、多套便签纸配色与记忆位置。
- **Obsidian 风格实时预览（Live Preview）**：底层由 CodeMirror 6 驱动，平时展示渲染后的标题、粗斜体、删除线、行内代码、引用块、链接与可点击勾选的 `- [ ]` 待办框；光标点入即展开原始 Markdown 语法。
- **本地 Markdown 目录为真源**：每条便签存为一个独立 `.md` 文件（YAML Frontmatter 存窗口元数据 + 纯 Markdown 正文），零数据库锁、天然兼容 Obsidian 与 Git。
- **跨平台设计**：核心逻辑沉淀在纯 Rust crate `crates/daynote-core`，平台特定窗口能力隔离在 `src-tauri/src/platform/`，面向 Windows 首发并低成本移植 macOS / Linux。

## 快速开始

Windows 下可直接双击根目录的 `start.cmd` 一键启动（首次运行会自动安装前端依赖）；也可通过命令行启动：

```bash
pnpm install
pnpm tauri dev
```

## 常用脚本

```bash
pnpm typecheck          # TypeScript 类型检查
pnpm test               # 前端单元测试 (Vitest)
pnpm build              # 构建前端静态资源
cargo test -p daynote-core  # 运行 Rust 核心库测试
pnpm tauri build        # 打包桌面安装包
```
