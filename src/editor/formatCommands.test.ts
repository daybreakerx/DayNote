import { EditorSelection, EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { insertMarkdownLink, toggleInlineWrap } from "./formatCommands";

function createFakeView(doc: string, from: number, to = from) {
  let state = EditorState.create({
    doc,
    selection: EditorSelection.range(from, to),
  });
  const view = {
    get state() {
      return state;
    },
    dispatch(...specs: Parameters<EditorState["update"]>[]) {
      const tr =
        specs.length === 1 && "state" in (specs[0] as object)
          ? (specs[0] as ReturnType<EditorState["update"]>)
          : state.update(...specs);
      state = tr.state;
    },
  } as unknown as EditorView;

  return {
    view,
    getDoc: () => state.doc.toString(),
    getSelection: () => ({
      from: state.selection.main.from,
      to: state.selection.main.to,
    }),
  };
}

describe("formatCommands", () => {
  it("wraps and unwraps bold text cleanly", () => {
    const editor = createFakeView("hello world", 6, 11);
    toggleInlineWrap(editor.view, "**");
    expect(editor.getDoc()).toBe("hello **world**");
    expect(editor.getSelection()).toEqual({ from: 8, to: 13 });

    // Toggling again unwraps the surrounding markers.
    toggleInlineWrap(editor.view, "**");
    expect(editor.getDoc()).toBe("hello world");
    expect(editor.getSelection()).toEqual({ from: 6, to: 11 });
  });

  it("unwraps when selection explicitly includes outer markers", () => {
    const editor = createFakeView("==important==", 0, 13);
    toggleInlineWrap(editor.view, "==");
    expect(editor.getDoc()).toBe("important");
    expect(editor.getSelection()).toEqual({ from: 0, to: 9 });
  });

  it("inserts paired markers on empty selection and removes empty pair on second toggle", () => {
    const editor = createFakeView("abc ", 4, 4);
    toggleInlineWrap(editor.view, "~~");
    expect(editor.getDoc()).toBe("abc ~~~~");
    expect(editor.getSelection()).toEqual({ from: 6, to: 6 });

    toggleInlineWrap(editor.view, "~~");
    expect(editor.getDoc()).toBe("abc ");
    expect(editor.getSelection()).toEqual({ from: 4, to: 4 });
  });

  it("does not mistake **bold** for *italic* when toggling italic", () => {
    const editor = createFakeView("**bold**", 2, 6);
    toggleInlineWrap(editor.view, "*");
    expect(editor.getDoc()).toBe("***bold***");
    expect(editor.getSelection()).toEqual({ from: 3, to: 7 });

    toggleInlineWrap(editor.view, "*");
    expect(editor.getDoc()).toBe("**bold**");
    expect(editor.getSelection()).toEqual({ from: 2, to: 6 });
  });

  it("inserts markdown links for plain text, URLs, and empty selections", () => {
    const textSel = createFakeView("DayNote", 0, 7);
    insertMarkdownLink(textSel.view);
    expect(textSel.getDoc()).toBe("[DayNote](url)");
    expect(textSel.getSelection()).toEqual({ from: 10, to: 13 });

    const urlSel = createFakeView("https://example.com", 0, 19);
    insertMarkdownLink(urlSel.view);
    expect(urlSel.getDoc()).toBe("[](https://example.com)");
    expect(urlSel.getSelection()).toEqual({ from: 1, to: 1 });

    const emptySel = createFakeView("", 0, 0);
    insertMarkdownLink(emptySel.view);
    expect(emptySel.getDoc()).toBe("[](url)");
    expect(emptySel.getSelection()).toEqual({ from: 1, to: 1 });
  });

  it("does not corrupt multiple wrapped spans when toggling bold across them", () => {
    const editor = createFakeView("**foo** and **bar**", 0, 19);
    toggleInlineWrap(editor.view, "**");
    expect(editor.getDoc()).toBe("****foo** and **bar****");
  });
});
