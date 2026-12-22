import { buildInsertMarkdownTransaction } from "@daybreakerx/markdown-editor/core";
import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { toSharedInsertPayload } from "./insertMarkdownPayload";

function applyPayload(
  doc: string,
  selection: { anchor: number; head?: number },
  payload: Parameters<typeof toSharedInsertPayload>[0]
) {
  const state = EditorState.create({
    doc,
    selection: EditorSelection.range(
      selection.anchor,
      selection.head ?? selection.anchor
    ),
  });
  const tr = state.update(
    buildInsertMarkdownTransaction(state, toSharedInsertPayload(payload))
  );
  return tr.state;
}

describe("toSharedInsertPayload", () => {
  it("maps block: false to kind: wrap with before/after", () => {
    expect(
      toSharedInsertPayload({
        prefix: "**",
        suffix: "**",
        placeholder: "粗体",
        block: false,
      })
    ).toEqual({
      kind: "wrap",
      before: "**",
      after: "**",
      placeholder: "粗体",
    });
  });

  it("maps block: true to kind: block", () => {
    expect(
      toSharedInsertPayload({
        prefix: "# ",
        placeholder: "标题",
        block: true,
      })
    ).toEqual({
      kind: "block",
      before: "# ",
      after: "",
      placeholder: "标题",
    });
  });

  it("normalizes missing suffix / placeholder to empty strings", () => {
    expect(
      toSharedInsertPayload({ prefix: "- ", block: true })
    ).toEqual({
      kind: "block",
      before: "- ",
      after: "",
      placeholder: "",
    });
  });

  it("normalizes null suffix / placeholder from IPC payloads", () => {
    expect(
      toSharedInsertPayload({
        prefix: "> ",
        suffix: null,
        placeholder: null,
        block: true,
      })
    ).toEqual({
      kind: "block",
      before: "> ",
      after: "",
      placeholder: "",
    });
  });

  it("wraps a non-empty selection for block: false", () => {
    const next = applyPayload(
      "hello",
      { anchor: 0, head: 5 },
      { prefix: "**", suffix: "**", placeholder: "粗体", block: false }
    );
    expect(next.doc.toString()).toBe("**hello**");
  });

  it("inserts and selects the placeholder on an empty selection", () => {
    const next = applyPayload(
      "",
      { anchor: 0 },
      { prefix: "**", suffix: "**", placeholder: "粗体", block: false }
    );
    expect(next.doc.toString()).toBe("**粗体**");
    const range = next.selection.main;
    expect(next.doc.sliceString(range.from, range.to)).toBe("粗体");
  });

  it("replaces an empty line for block: true", () => {
    const next = applyPayload(
      "",
      { anchor: 0 },
      { prefix: "# ", placeholder: "标题", block: true }
    );
    expect(next.doc.toString()).toBe("# 标题");
  });

  it("appends on a new line when the current line is not empty", () => {
    const next = applyPayload(
      "正文",
      { anchor: 2 },
      { prefix: "# ", placeholder: "标题", block: true }
    );
    expect(next.doc.toString()).toBe("正文\n# 标题");
  });
});
