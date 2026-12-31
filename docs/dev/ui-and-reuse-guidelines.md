# UI 一致性、组件复用与编辑器集成规范

> **阅读时机**：新增或修改 `src/components/`、`src/index.css`、任何弹层/下拉/弹窗/Tooltip、或 `@daybreakerx/markdown-editor` 集成前阅读。

---

## 1. 禁用丑陋原生控件（硬规则）

- **严禁原生表单/弹窗控件**：界面中不得使用浏览器原生 `<select>`、`window.alert`、`window.confirm`、`window.prompt`，必须使用项目自定义暖纸风格组件。
- **严禁原生 `title=` 作为悬浮提示**：按钮、图标、列表项、拖拽把手、警告条等所有可见交互元素一律不得使用 HTML 原生 `title=` 属性（仅 `<iframe>` 无障碍命名等非 Tooltip 语义属性例外）。

## 2. Tooltip 统一规范

- 全部悬浮提示统一使用 `src/components/Tooltip.tsx`；快捷键提示通过其 `shortcut` prop 渲染统一 `<kbd>` 样式。
- 折叠态极矮窗口（`< 76px`）已由 `Tooltip.tsx` 自动切换为原生气泡桥接，业务组件不需要也不应再写原生 `title=` 兜底。
- 严禁在同一触发元素上混用 `<Tooltip>` 与原生 `title=`；打开下拉/溢出菜单的按钮（如 `+N`）在菜单可悬停弹出时，不要叠加互相遮挡冲突的 Tooltip。

## 3. 浮层、下拉与双主题一致性

- **视觉统一**：所有下拉菜单、气泡卡片统一使用暖纸圆角容器 + `.dn-popover-in` 入场动效；模态框统一使用半透暖炭遮罩（`bg-[#23201A]/45 backdrop-blur-[2px]`）、支持 `Esc` 关闭并正确设置 `aria-modal="true"`。
- **窄窗与折叠态边界**：便签窗口高度和宽度均可极小化，任何可能超出当前便签视口的菜单、配色板或提示卡片都必须考虑裁切问题——折叠态统一走 `note-popup` 独立窗口，展开态在容器内做视口边界约束。
- **双主题同步校验**：改动便签或编辑器相关样式时，必须同时验证 **暖纸浅色系**（Cream / Blush / Mint / Sky / Lavender）与 **暗色 Graphite（`data-theme="dark"`）** 下的文字、边框、代码高亮、Callout、Mermaid 与表格对比度。

## 4. 组件复用与防大文件膨胀

- **先查后写**：新增基础交互（弹窗壳、下拉菜单、二次确认删除、开关行、提示条）前，先检查现有组件是否可复用或抽离，避免在不同窗口各自手写一遍略有不同的 Tailwind 样式。
- **二次复用触发抽离**：同一交互或 UI 区块在两处以上出现（例如 `StickyNoteWindow` 与 `NotePopupWindow` 共享的溢出菜单/配色板/提示条，或多个支付 Modal 共享的弹窗壳），抽成共享组件并保持单一真源。
- **大文件拆分线**：向超千行组件（如 `StickyNoteWindow`、`SettingsWindow`、`DocumentWindow`）或超大 Rust 模块（如 `dock.rs`、`sync/mod.rs`、`commands.rs`）新增独立功能时，优先拆出内聚子组件/子模块与纯函数 helper（配 Vitest / Cargo 单测），而非继续把状态与 JSX/逻辑塞进主文件。
- **Mock 预览完整可用**：新增窗口或修改布局时，同步检查 `src/App.tsx` 非 Tauri 浏览器 Mock 容器尺寸与 `src/lib/bridge/` 降级实现，确保内容不被裁切且 L2 九窗回归通过。

## 5. `@daybreakerx/markdown-editor` 集成与滚动坑

- **CSS 变量特异性**：共享包在 `.dme-root` 自身声明了 `--dme-*` 默认值，会覆盖父容器行内变量；桌面端主题变量映射必须写在 `.dn-editor-host .dme-root` 选择器下（见 `src/index.css`）。
- **依赖安装策略**：`pnpm-workspace.yaml` 已通过 `minimumReleaseAgeExclude` 按包名豁免 `@daybreakerx/markdown-editor`，不得改写为按固定版本号豁免，否则每次升级共享包都会被延迟策略阻塞。
- **防止点击漂移**：编辑器内自定义 widget（Frontmatter 卡片、图片预览、分割线等）不要使用破坏 CodeMirror 高度测量的垂直外边距，统一在无 margin 壳层内用 padding 布局；同时保持 `.cm-content:focus` 无 WebView2 默认焦点框。
- **滚动记忆与输入法**：独立文档的滚动位置记忆必须覆盖最大化、窗口/正文调宽、字号缩放与编辑/阅读切换；行首待办简写（`[] ` / `【】 `）需经 CodeMirror `transactionFilter` 处理并兼容 WebView2 中文输入法组合态与括号内空格。
