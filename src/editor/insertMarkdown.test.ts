import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import type { InsertMarkdownPayload } from "../lib/bridge";
import { buildInsertMarkdownTransaction } from "./insertMarkdown";

function runInsert(
  doc: string,
  from: number,
  to: number,
  payload: InsertMarkdownPayload
) {
  const state = EditorState.create({
    doc,
    selection: EditorSelection.range(from, to),
  });
  const tr = state.update(buildInsertMarkdownTransaction(state, payload));
  return {
    doc: tr.state.doc.toString(),
    from: tr.state.selection.main.from,
    to: tr.state.selection.main.to,
    selected: tr.state.doc.sliceString(
      tr.state.selection.main.from,
      tr.state.selection.main.to
    ),
  };
}

describe("buildInsertMarkdownTransaction", () => {
  it("wraps non-empty selection for inline snippets", () => {
    const result = runInsert("hello world", 6, 11, {
      prefix: "**",
      suffix: "**",
      placeholder: "加粗文字",
      block: false,
    });
    expect(result.doc).toBe("hello **world**");
    expect(result.selected).toBe("world");
    expect(result.from).toBe(8);
    expect(result.to).toBe(13);
  });

  it("inserts placeholder and selects it on empty inline selection", () => {
    const result = runInsert("hello ", 6, 6, {
      prefix: "==",
      suffix: "==",
      placeholder: "高亮内容",
      block: false,
    });
    expect(result.doc).toBe("hello ==高亮内容==");
    expect(result.selected).toBe("高亮内容");
  });

  it("places caret between prefix and suffix when inline placeholder is omitted", () => {
    const result = runInsert("", 0, 0, {
      prefix: "[[",
      suffix: "]]",
      block: false,
    });
    expect(result.doc).toBe("[[]]");
    expect(result.from).toBe(2);
    expect(result.to).toBe(2);
  });

  it("inserts block snippet at start of empty or whitespace-only line", () => {
    const emptyLine = runInsert("first\n", 6, 6, {
      prefix: "## ",
      placeholder: "二级标题",
      block: true,
    });
    expect(emptyLine.doc).toBe("first\n## 二级标题");
    expect(emptyLine.selected).toBe("二级标题");

    const wsLine = runInsert("first\n   ", 9, 9, {
      prefix: "- [ ] ",
      placeholder: "待办事项",
      block: true,
    });
    expect(wsLine.doc).toBe("first\n- [ ] 待办事项");
    expect(wsLine.selected).toBe("待办事项");
  });

  it("appends a newline before block snippet when current line is non-empty", () => {
    const result = runInsert("existing line", 5, 5, {
      prefix: "```ts\n",
      placeholder: "code",
      suffix: "\n```",
      block: true,
    });
    expect(result.doc).toBe("existing line\n```ts\ncode\n```");
    expect(result.selected).toBe("code");
  });

  it("handles block snippet without placeholder cleanly", () => {
    const result = runInsert("above", 5, 5, {
      prefix: "---\n",
      block: true,
    });
    expect(result.doc).toBe("above\n---\n");
    expect(result.from).toBe(10);
    expect(result.to).toBe(10);
  });
});
