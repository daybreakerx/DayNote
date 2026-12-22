import type {
  InsertMarkdownPayload as SharedInsertMarkdownPayload,
} from "@daybreakerx/markdown-editor/core";
import type { InsertMarkdownPayload } from "./bridge";

/**
 * 桌面端速查表 / 跨窗口 IPC 使用的插入契约（`prefix` / `suffix` / `block`）
 * 与 `@daybreakerx/markdown-editor` 的 `kind` 枚举契约之间的双向适配。
 *
 * 语义映射（两边的 `buildInsertMarkdownTransaction` 行为完全等价）：
 * - `block: true`  -> `kind: "block"`：当前行空白时整行替换，否则在行尾追加 `\n` + 片段
 * - `block: false` -> `kind: "wrap"`：有选区时包裹选区，无选区时插入片段并选中占位符
 *
 * 桌面端 Rust 侧 `cheatsheet.rs` 与 `bridge` 的 IPC 契约保持不变，
 * 仅在进入共享编辑器前做一次结构转换。
 */
export function toSharedInsertPayload(
  payload: InsertMarkdownPayload
): SharedInsertMarkdownPayload {
  return {
    kind: payload.block ? "block" : "wrap",
    before: payload.prefix,
    after: payload.suffix ?? "",
    placeholder: payload.placeholder ?? "",
  };
}
