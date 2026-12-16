import { EditorState, type TransactionSpec } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import {
  createTodoExtension,
  findTodoShorthandReplacement,
  handleTodoBackspace,
  handleTodoEnter,
  toggleTodoOnSelection,
} from "./todoCommands";

function createFakeView(
  doc: string,
  selection: { anchor: number; head?: number }
) {
  let state = EditorState.create({
    doc,
    selection,
  });

  const view = {
    get state() {
      return state;
    },
    dispatch(spec: TransactionSpec) {
      state = state.update(spec).state;
    },
  } as unknown as EditorView;

  return {
    view,
    getDoc: () => state.doc.toString(),
    getSelection: () => state.selection.main,
  };
}

describe("toggleTodoOnSelection", () => {
  it("inserts an unchecked task on an empty line and places caret at end", () => {
    const { view, getDoc, getSelection } = createFakeView("", { anchor: 0 });
    expect(toggleTodoOnSelection(view)).toBe(true);
    expect(getDoc()).toBe("- [ ] ");
    expect(getSelection().head).toBe(6);
  });

  it("converts plain, bullet, and ordered lines into tasks preserving indent and caret", () => {
    const plain = createFakeView("  买牛奶", { anchor: 3 });
    toggleTodoOnSelection(plain.view);
    expect(plain.getDoc()).toBe("  - [ ] 买牛奶");
    expect(plain.getSelection().head).toBe(9);

    const bullet = createFakeView("- 整理周报", { anchor: 6 });
    toggleTodoOnSelection(bullet.view);
    expect(bullet.getDoc()).toBe("- [ ] 整理周报");
    expect(bullet.getSelection().head).toBe(10);

    const ordered = createFakeView("1. 确认发版", { anchor: 7 });
    toggleTodoOnSelection(ordered.view);
    expect(ordered.getDoc()).toBe("- [ ] 确认发版");
    expect(ordered.getSelection().head).toBe(10);
  });

  it("toggles between unchecked and checked on a single task line", () => {
    const { view, getDoc } = createFakeView("- [ ] 写单测", { anchor: 8 });
    toggleTodoOnSelection(view);
    expect(getDoc()).toBe("- [x] 写单测");

    toggleTodoOnSelection(view);
    expect(getDoc()).toBe("- [ ] 写单测");
  });

  it("handles multi-line selection consistently", () => {
    const mixed = createFakeView("任务一\n- [ ] 任务二\n3. 任务三", {
      anchor: 0,
      head: 19,
    });
    toggleTodoOnSelection(mixed.view);
    expect(mixed.getDoc()).toBe("- [ ] 任务一\n- [ ] 任务二\n- [ ] 任务三");

    // All tasks with at least one unchecked -> check all
    toggleTodoOnSelection(mixed.view);
    expect(mixed.getDoc()).toBe("- [x] 任务一\n- [x] 任务二\n- [x] 任务三");

    // All checked -> uncheck all
    toggleTodoOnSelection(mixed.view);
    expect(mixed.getDoc()).toBe("- [ ] 任务一\n- [ ] 任务二\n- [ ] 任务三");
  });
});

describe("handleTodoEnter", () => {
  it("continues a task item with matching indent and unchecked marker", () => {
    const { view, getDoc, getSelection } = createFakeView("  - [x] 已完成任务", {
      anchor: 13,
    });
    expect(handleTodoEnter(view)).toBe(true);
    expect(getDoc()).toBe("  - [x] 已完成任务\n  - [ ] ");
    expect(getSelection().head).toBe("  - [x] 已完成任务\n  - [ ] ".length);
  });

  it("splits text at caret onto the next task line", () => {
    const { view, getDoc } = createFakeView("- [ ] 前半句后半句", {
      anchor: 9,
    });
    expect(handleTodoEnter(view)).toBe(true);
    expect(getDoc()).toBe("- [ ] 前半句\n- [ ] 后半句");
  });

  it("clears an empty task item on Enter to exit the list", () => {
    const { view, getDoc, getSelection } = createFakeView("  - [ ] ", {
      anchor: 8,
    });
    expect(handleTodoEnter(view)).toBe(true);
    expect(getDoc()).toBe("");
    expect(getSelection().head).toBe(0);
  });

  it("does not intercept Enter on plain lines", () => {
    const { view, getDoc } = createFakeView("普通文本", { anchor: 4 });
    expect(handleTodoEnter(view)).toBe(false);
    expect(getDoc()).toBe("普通文本");
  });
});

describe("handleTodoBackspace", () => {
  it("removes an empty task prefix in one press", () => {
    const { view, getDoc, getSelection } = createFakeView("- [ ] ", {
      anchor: 6,
    });
    expect(handleTodoBackspace(view)).toBe(true);
    expect(getDoc()).toBe("");
    expect(getSelection().head).toBe(0);
  });

  it("does not intercept Backspace when the task has content", () => {
    const { view, getDoc } = createFakeView("- [ ] a", { anchor: 7 });
    expect(handleTodoBackspace(view)).toBe(false);
    expect(getDoc()).toBe("- [ ] a");
  });
});

describe("findTodoShorthandReplacement", () => {
  it("matches leading ASCII and Chinese brackets followed by space", () => {
    const ascii = EditorState.create({
      doc: "  [] ",
      selection: { anchor: 5 },
    });
    expect(findTodoShorthandReplacement(ascii)).toEqual({
      from: 2,
      to: 5,
      insert: "- [ ] ",
    });

    const chinese = EditorState.create({
      doc: "【】 ",
      selection: { anchor: 3 },
    });
    expect(findTodoShorthandReplacement(chinese)).toEqual({
      from: 0,
      to: 3,
      insert: "- [ ] ",
    });

    const ideographicSpace = EditorState.create({
      doc: "【】\u3000",
      selection: { anchor: 3 },
    });
    expect(findTodoShorthandReplacement(ideographicSpace)).toEqual({
      from: 0,
      to: 3,
      insert: "- [ ] ",
    });

    const spacedAscii = EditorState.create({
      doc: " [ ] ",
      selection: { anchor: 5 },
    });
    expect(findTodoShorthandReplacement(spacedAscii)).toEqual({
      from: 1,
      to: 5,
      insert: "- [ ] ",
    });

    const spacedChinese = EditorState.create({
      doc: "【 】 ",
      selection: { anchor: 4 },
    });
    expect(findTodoShorthandReplacement(spacedChinese)).toEqual({
      from: 0,
      to: 4,
      insert: "- [ ] ",
    });
  });

  it("ignores brackets in the middle of a line", () => {
    const mid = EditorState.create({
      doc: "hello [] ",
      selection: { anchor: 9 },
    });
    expect(findTodoShorthandReplacement(mid)).toBeNull();
  });
});

describe("createTodoExtension shorthand transactionFilter", () => {
  it("expands [] + space on user input transaction without re-entrant dispatch", () => {
    let state = EditorState.create({
      doc: "[]",
      selection: { anchor: 2 },
      extensions: [createTodoExtension()],
    });

    state = state.update({
      changes: { from: 2, to: 2, insert: " " },
      selection: { anchor: 3 },
      userEvent: "input.type",
    }).state;

    expect(state.doc.toString()).toBe("- [ ] ");
    expect(state.selection.main.head).toBe(6);
  });

  it("expands Chinese 【】 + space on IME compose input", () => {
    let state = EditorState.create({
      doc: "  【】",
      selection: { anchor: 4 },
      extensions: [createTodoExtension()],
    });

    state = state.update({
      changes: { from: 4, to: 4, insert: " " },
      selection: { anchor: 5 },
      userEvent: "input.type.compose",
    }).state;

    expect(state.doc.toString()).toBe("  - [ ] ");
    expect(state.selection.main.head).toBe(8);
  });

  it("does not expand on external sync or undo", () => {
    const initial = EditorState.create({
      doc: "",
      extensions: [createTodoExtension()],
    });

    const synced = initial.update({
      changes: { from: 0, to: 0, insert: "[] " },
      selection: { anchor: 3 },
      userEvent: "sync.external",
    }).state;
    expect(synced.doc.toString()).toBe("[] ");

    const undone = initial.update({
      changes: { from: 0, to: 0, insert: "[] " },
      selection: { anchor: 3 },
      userEvent: "undo",
    }).state;
    expect(undone.doc.toString()).toBe("[] ");
  });

  it("expands IME commit without userEvent and supports [ ] + space", () => {
    let state = EditorState.create({
      doc: "[ ]",
      selection: { anchor: 3 },
      extensions: [createTodoExtension()],
    });

    state = state.update({
      changes: { from: 3, to: 3, insert: " " },
      selection: { anchor: 4 },
    }).state;

    expect(state.doc.toString()).toBe("- [ ] ");
    expect(state.selection.main.head).toBe(6);
  });
});
