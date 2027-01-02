# DayNote — 工程宪法与协作索引

**DayNote** 是一款基于 **Tauri v2 + React 19 + CodeMirror 6（`@daybreakerx/markdown-editor`）** 的本地优先桌面多浮窗 Markdown 便签应用。

---

## 架构红线

1. **核心逻辑下沉**：Markdown 解析、Frontmatter 序列化、原子写盘、`.daynote/meta.json` 外部元数据与重命名追踪必须留在 `crates/daynote-core`，严禁引入任何 Tauri / GTK / Win32 依赖。
2. **平台差异隔离**：Windows / macOS / Linux 专属系统调用与窗口行为必须放在 `src-tauri/src/platform/` 下，按 `#[cfg(target_os = "...")]` 隔离。
3. **前端 IPC 统一走桥接层**：组件不得直接散落调用 `@tauri-apps/api`，统一经 `src/lib/bridge/`，保证浏览器 Mock 预览、Vitest 单测与 L2 E2E 可用。
4. **本地 `.md` 零损耗与离线优先**：便签正文以原始纯文本 Markdown 保存，禁止引入会改写用户语法的富文本序列化层；云同步为显式可选能力，未登录时不发起任何云同步或账号请求（匿名产品遥测独立于云同步，默认开启、无账号/便签数据且可在「设置 → 常规」一键关闭，关闭时同步停发云同步性能诊断）。
5. **跨端同步边界**：云端后端位于同级私有仓库 `../DayNote-Cloud`（协议契约以 `../DayNote-Cloud/packages/shared/src/schemas.ts` 为准）。仅同步便签内容、`starred`、`mcp_visible`、`color` 与 WebP 图片；窗口几何、`pinned` 与折叠态仅保留在本地 `.daynote/meta.json`。

---

## 长期工程决策原则

- **修根因，不打表层补丁**：遇到焦点错乱、竞态、同步死锁或 UI 闪烁，优先修正状态机或单一真源，避免靠 `setTimeout` 延迟或多处重复判空掩盖症状。
- **复用优先于复制**：新增弹窗、下拉、Tooltip、主题色变量或 IPC 封装前，先查找已有原语；同一 UI 或状态模式出现第 2 次、或向超千行文件新增独立功能区块时，提取内聚组件/模块与纯逻辑 helper，不再往主文件堆砌。
- **UI 一致性**：禁止在界面交互控件上使用原生 `<select>`、`title=`、`window.alert`/`confirm`（详细规则见 `docs/dev/ui-and-reuse-guidelines.md`）。

---

## 文档索引（按需阅读）

改动对应领域代码前，先阅读对应的专题文档；所有文档均只沉淀**无法从局部代码直接推断的高价值约束与踩坑经验**。

| 文档 | 作用 | 阅读时机 |
| --- | --- | --- |
| [docs/dev/windows-and-ui-pitfalls.md](docs/dev/windows-and-ui-pitfalls.md) | Win32、WebView2、多窗口生命周期、贴边（Dock）与无激活浮层踩坑手册 | 修改 `platform/`、`dock.rs`、`windows.rs`、`tray.rs`、`note_popup.rs`、`utility_reveal.rs`、窗口显隐/焦点/圆角/CSP 前 |
| [docs/dev/sync-and-storage-invariants.md](docs/dev/sync-and-storage-invariants.md) | 纯净 `.md` 存储、云同步/认证状态机、SSE 与资产上传不变量 | 修改 `crates/daynote-core/`、`src-tauri/src/sync/`、`watcher.rs` 或账号/同步/付费交互前 |
| [docs/dev/ui-and-reuse-guidelines.md](docs/dev/ui-and-reuse-guidelines.md) | UI 一致性硬规则、组件复用边界、双主题与 `@daybreakerx/markdown-editor` 集成约束 | 新增或修改 `src/components/`、`src/index.css`、弹层/Tooltip 或编辑器集成前 |
| [docs/dev/dev-testing-and-release.md](docs/dev/dev-testing-and-release.md) | `.daynote-dev` 隔离、Windows 工具链避坑、L2/L3 E2E 与多渠道发版流水线 | 修改脚本、CI、E2E、更新器、打包配置或执行发版前 |
| [README.md](README.md) / [README.zh-CN.md](README.zh-CN.md) | 面向终端用户的中英双语产品说明 | 面向用户的产品能力新增或变更时（只以现态陈述功能，禁止历史演进、防御性措辞与内部实现口吻） |

---

## 文档自维护协议

**什么该写进 `docs/dev/`**：同时满足「仅读当前局部代码难以推断」「历史上已踩坑或回归成本高」「长期有效」的条目，格式保持精炼（2–4 行：**约束/根因 → 正确做法**）。

**严禁写进文档**：目录树清单、文件/组件枚举、函数签名、代码行号、临时 TODO、阶段/PR 编号、以及不写也会自然做对的泛泛原则。

**更新触发门禁**（在同一次提交内顺手完成；日常普通功能开发、加文件或显而易见的修复不碰文档）：
1. 解决了跨对话容易再犯的非显然踩坑或回归（OS/WebView2/并发竞态/跨端契约）→ 追加精炼条目到对应专题文档；
2. 用户在对话中明确纠偏了约定、UI 审美标准或架构偏好 → 直接沉淀为规则；
3. 变更了架构红线、外部契约、测试隔离或发版机制 → 同步对应段落；
4. 代码重构移除了文档中记录的旧坑或旧机制 → **立即删除过时条目**（删旧与增新同等重要）。

---

## 常用开发与校验命令

- 前端安装：`pnpm install --frozen-lockfile`
- 前端全量校验（Biome + TypeScript + Vitest + Vite Build）：`pnpm check`
- Rust 核心单测：`cargo test -p daynote-core`
- Rust Tauri 单测（Windows）：`cargo test --manifest-path src-tauri/Cargo.toml --lib`
- Rust 全工作区检查：`cargo check --workspace`
- 本地桌面预览（隔离在 `.daynote-dev/`）：`pnpm tauri dev`（或双击 `start.cmd`；清空测试数据用 `pnpm dev:clean`）
- 同步三处版本号（`package.json` / `tauri.conf.json` / `Cargo.toml`）：`pnpm bump <x.y.z>`

---

## Git 与发版约束

1. 严禁提交 `node_modules/`、`target/`、构建产物、签名私钥或大体积媒体。
2. **日常提交与推送免确认**：本地校验通过后可直接 `git commit` 并推送至 `origin main`；**仅在发布新 Release（执行 `pnpm bump`、打 `v*` tag 或触发正式发版）前必须先征得用户确认**。
