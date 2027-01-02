# Windows / WebView2 / 多窗口与浮层踩坑手册

> **阅读时机**：修改 `src-tauri/src/platform/`、`dock.rs`、`windows.rs`、`tray.rs`、`note_popup.rs`、`utility_reveal.rs`、`recovery.rs`、窗口显隐/焦点/圆角/CSP 或多窗交互逻辑前阅读。

---

## 1. 任务栏幽灵窗与 `WS_EX_TOOLWINDOW` 顺序

- **根因**：在窗口已经显示后再补设 `WS_EX_TOOLWINDOW`，或直接调用 `tao` 的 `window.show()`，会导致任务栏闪出空白幽灵图标，并意外激活窗口抢走当前前台焦点。
- **正确做法**：非独立文档类的工具窗与浮窗（便签、托盘菜单、托盘预览、`note-popup`）必须在显示前于主线程同步设置 `WS_EX_TOOLWINDOW` 并清除 `WS_EX_APPWINDOW`，随后通过 Win32 `SW_SHOWNOACTIVATE`（`show_window_no_activate_sync`）显示。

## 2. 无激活浮窗不抢焦、置顶恢复与防主线程嵌套派发

- **根因**：`note-popup`、`tray-preview`、`dock` 句柄等浮窗如果抢走焦点，会导致主便签失焦触发意外隐藏或打断输入；`tray-preview`/`note-popup` 若仅调 `ShowWindow(SW_SHOWNOACTIVATE)` 而不重申 `HWND_TOPMOST`，在隐藏/锁屏/竞争置顶窗后会被微信或最大化窗口遮挡；已在主线程执行 Win32 回调时再次调用 `app.run_on_main_thread(...)` 会引发嵌套派发死锁或时序倒挂。
- **正确做法**：辅助浮窗统一启用 `WS_EX_NOACTIVATE`（需可点击的预览窗除外）+ 移动/置顶带 `SWP_NOACTIVATE`；显示置顶无激活浮窗统一走 `show_topmost_window_no_activate_on_main_thread`（同步施加 `WS_EX_TOOLWINDOW`、`SW_SHOWNOACTIVATE` 与无条件 `SetWindowPos(HWND_TOPMOST, ..., SWP_NOACTIVATE)`），并拦截 `CloseRequested` 改为隐藏；主线程路径直接调用 `*_sync` 变体，不要嵌套 `run_on_main_thread`。

## 3. 折叠态 `note-popup` 二次点击重开竞态

- **根因**：折叠态便签高度过矮，溢出菜单/配色板等通过独立窗口 `note-popup` 展示；用户再次点击触发按钮意图关闭时，弹窗的 `blur` 隐藏事件早于按钮的 `click` 到达，导致刚关掉又被本次点击立刻重新打开。
- **正确做法**：在关闭弹窗时记录短时抑制时间戳（并做好折叠态窗口状态与 `resize` 竞态同步），点击触发器在抑制窗口内视为“刚关闭”，不再重新弹出。

## 4. 启动白屏、WebView2 并发争用与延迟 Reveal

- **根因**：窗口创建时若立即显示会闪白屏；同时并发拉起大量 WebView2 实例会在启动期互相争抢初始化资源；而窗口处于 `WS_VISIBLE = false` 时，Chromium 可能节流 `requestAnimationFrame`，导致单纯依赖 rAF 的显示回调被无限推迟。
- **正确做法**：窗口默认以隐藏状态创建，前端在首帧渲染后用双 `requestAnimationFrame` 并行 `60ms` 兜底定时器触发 `revealCurrentWindow`；启动恢复多窗口控制节奏避免 WebView2 并发争用，且非用户显式新建/聚焦场景不得在 reveal 时抢夺前台焦点。

## 5. 贴边（Dock）锁顺序、自愈与 Z-Order

- **根因**：在持有 dock mutex 期间同步读取或修改系统窗口几何（move/resize），会与系统窗口事件回调形成 AB-BA 死锁；系统切换全屏、桌面/账户切换或最小化会触发被动 `Moved`/`Resized` 与 `(-32000, -32000)` 坐标，若不区分用户拖拽与系统移动，会永久清除贴边状态或破坏置顶 Z-Order。
- **正确做法**：始终在释放 dock mutex 后再读取窗口几何；自动脱离贴边必须同时满足显式鼠标拖拽标记（`user_drag_detected`）与有效在屏坐标，被动系统移动仅贴回当前工作区边缘、最小化/退化坐标直接忽略；贴边隐藏位置与置顶 Z-Order 自愈采用指数退避与节流恢复；悬停展开结合安全三角（hover intent）与选区保持（active selection hold），避免划过或框选文字时抽搐收起。

## 6. Win10 与 Win11 透明圆角差异

- **根因**：Win11 支持 DWM 原生圆角属性，Win10 无对应能力，无边框窗口若仅靠 CSS `border-radius` 会露出直角背景或黑边；分层贴边句柄（tag-style handle）需要精确的非矩形命中区。
- **正确做法**：Win11 走 DWM 圆角，Win10 配合透明无边框与 Win32 `SetWindowRgn` / 分层窗口实现圆角及贴边句柄；窗口尺寸或贴边模式变更后同步刷新窗口区域。

## 7. WebView2 CSP 与 CodeMirror 兼容

- **根因**：CodeMirror 6 运行时依赖动态内联样式，且 Tauri 默认资产 CSP 修改策略会收紧 `style-src`，一旦去掉 `'unsafe-inline'` 会直接破坏编辑器排版与高亮。
- **正确做法**：`src-tauri/tauri.conf.json` 的 CSP 必须保留 `style-src 'self' 'unsafe-inline'`，并在 `dangerousDisableAssetCspModification` 中保留 `"style-src"`；新增内嵌第三方页面（如支付页）时显式配置最小范围 `frame-src`。

## 8. 退出重入与启动崩溃自愈

- **根因**：应用退出流程中残余的失焦/鼠标/托盘事件可能再次触发辅助浮窗创建；退出过程中用户再次启动实例时若丢弃信号会表现为“打不开”。
- **正确做法**：所有按需创建浮窗的入口（如 `note_popup`、托盘窗）必须先检查全局退出标志 `is_app_exiting(app)`；退出期收到二次启动事件时保留重放（relaunch）机制；启动期连续崩溃由 `recovery.rs` 接管进入安全模式修复窗，不得跳过该保护。
