import {
  EditorSelection,
  type EditorState,
  type TransactionSpec,
} from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { InsertMarkdownPayload } from "../lib/bridge";

/**
 * Computes a CodeMirror transaction spec for inserting a Markdown snippet from the cheatsheet:
 * - `block: true`: inserts at line start when the current line is empty/whitespace-only,
 *   otherwise appends `\n` at the end of the current line; selects `placeholder` (or places
 *   the caret right after `prefix` when there is no placeholder).
 * - `block: false`: wraps the current non-empty selection with `prefix + selected + suffix`,
 *   or inserts `prefix + placeholder + suffix` and selects `placeholder`.
 */
export function buildInsertMarkdownTransaction(
  state: EditorState,
  payload: InsertMarkdownPayload
): TransactionSpec {
  const prefix = payload.prefix ?? "";
  const suffix = payload.suffix ?? "";
  const placeholder = payload.placeholder ?? "";
  const range = state.selection.main;

  if (payload.block) {
    const line = state.doc.lineAt(range.to);
    const snippet = `${prefix}${placeholder}${suffix}`;

    if (line.text.trim().length === 0) {
      const placeholderStart = line.from + prefix.length;
      return {
        changes: { from: line.from, to: line.to, insert: snippet },
        selection: EditorSelection.range(
          placeholderStart,
          placeholderStart + placeholder.length
        ),
        scrollIntoView: true,
        userEvent: "input.cheatsheet",
      };
    }

    const insertPos = line.to;
    const placeholderStart = insertPos + 1 + prefix.length;
    return {
      changes: { from: insertPos, to: insertPos, insert: `\n${snippet}` },
      selection: EditorSelection.range(
        placeholderStart,
        placeholderStart + placeholder.length
      ),
      scrollIntoView: true,
      userEvent: "input.cheatsheet",
    };
  }

  if (!range.empty) {
    const selected = state.doc.sliceString(range.from, range.to);
    const insert = `${prefix}${selected}${suffix}`;
    const contentStart = range.from + prefix.length;
    return {
      changes: { from: range.from, to: range.to, insert },
      selection: EditorSelection.range(
        contentStart,
        contentStart + selected.length
      ),
      scrollIntoView: true,
      userEvent: "input.cheatsheet",
    };
  }

  const insert = `${prefix}${placeholder}${suffix}`;
  const placeholderStart = range.from + prefix.length;
  return {
    changes: { from: range.from, to: range.to, insert },
    selection: EditorSelection.range(
      placeholderStart,
      placeholderStart + placeholder.length
    ),
    scrollIntoView: true,
    userEvent: "input.cheatsheet",
  };
}

export function applyInsertMarkdown(
  view: EditorView,
  payload: InsertMarkdownPayload
): void {
  const spec = buildInsertMarkdownTransaction(view.state, payload);
  view.dispatch(spec);
  view.focus();
}
