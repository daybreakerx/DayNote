import {
  EditorState,
  type ChangeSpec,
  type Extension,
} from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";

const TASK_LINE_RE = /^(\s*)([-*+])\s+\[([ xX])\]([ \t]?)(.*)$/;
const BULLET_LINE_RE = /^(\s*)([-*+])\s+(.*)$/;
const ORDERED_LINE_RE = /^(\s*)(\d+[.)])\s+(.*)$/;
const TODO_SHORTHAND_RE =
  /^(\s*)(?:\[[ \u00A0]?\]|【[ \u00A0\u3000]?】)[ \u00A0\u3000]$/;

interface ParsedLine {
  lineNumber: number;
  from: number;
  to: number;
  text: string;
  kind: "task-unchecked" | "task-checked" | "bullet" | "ordered" | "plain";
  indent: string;
  prefixLen: number;
}

function parseLine(
  lineNumber: number,
  from: number,
  to: number,
  text: string
): ParsedLine {
  const taskMatch = TASK_LINE_RE.exec(text);
  if (taskMatch) {
    const [, indent, marker, mark, spaceAfter] = taskMatch;
    return {
      lineNumber,
      from,
      to,
      text,
      kind: mark.toLowerCase() === "x" ? "task-checked" : "task-unchecked",
      indent,
      prefixLen: indent.length + marker.length + 1 + 3 + spaceAfter.length,
    };
  }

  const bulletMatch = BULLET_LINE_RE.exec(text);
  if (bulletMatch) {
    const [, indent, , body] = bulletMatch;
    return {
      lineNumber,
      from,
      to,
      text,
      kind: "bullet",
      indent,
      prefixLen: text.length - body.length,
    };
  }

  const orderedMatch = ORDERED_LINE_RE.exec(text);
  if (orderedMatch) {
    const [, indent, , body] = orderedMatch;
    return {
      lineNumber,
      from,
      to,
      text,
      kind: "ordered",
      indent,
      prefixLen: text.length - body.length,
    };
  }

  const indentMatch = /^(\s*)/.exec(text);
  const indent = indentMatch ? indentMatch[1] : "";
  return {
    lineNumber,
    from,
    to,
    text,
    kind: "plain",
    indent,
    prefixLen: indent.length,
  };
}

/**
 * Toggles Markdown task list status on the active line(s) covered by the selection:
 * - Plain / bullet / ordered / empty lines -> `- [ ] ...`
 * - If all selected lines are tasks: checks all if any is unchecked, otherwise unchecks all.
 */
export function toggleTodoOnSelection(view: EditorView): boolean {
  const { state } = view;
  const { doc, selection } = state;

  const lineNumbers = new Set<number>();
  for (const range of selection.ranges) {
    const startLine = doc.lineAt(range.from).number;
    let endPos = range.to;
    if (range.to > range.from && doc.lineAt(range.to).from === range.to) {
      endPos = range.to - 1;
    }
    const endLine = doc.lineAt(endPos).number;
    for (let n = startLine; n <= endLine; n += 1) {
      lineNumbers.add(n);
    }
  }

  const parsedLines = Array.from(lineNumbers)
    .sort((a, b) => a - b)
    .map((n) => {
      const line = doc.line(n);
      return parseLine(n, line.from, line.to, line.text);
    });

  if (parsedLines.length === 0) return false;

  const allTasks = parsedLines.every(
    (item) => item.kind === "task-unchecked" || item.kind === "task-checked"
  );
  const anyUnchecked = parsedLines.some(
    (item) => item.kind === "task-unchecked"
  );

  const changes: ChangeSpec[] = [];

  for (const item of parsedLines) {
    if (allTasks) {
      const targetMark = anyUnchecked ? "x" : " ";
      const currentMark = item.kind === "task-checked" ? "x" : " ";
      if (targetMark === currentMark) continue;
      const bracketIndex = item.text.indexOf("[");
      if (bracketIndex >= 0) {
        changes.push({
          from: item.from + bracketIndex + 1,
          to: item.from + bracketIndex + 2,
          insert: targetMark,
        });
      }
    } else if (item.kind !== "task-unchecked" && item.kind !== "task-checked") {
      changes.push({
        from: item.from + item.indent.length,
        to: item.from + item.prefixLen,
        insert: "- [ ] ",
      });
    }
  }

  if (changes.length === 0) return true;

  const changeSet = state.changes(changes);
  const nextAnchor = changeSet.mapPos(selection.main.anchor, 1);
  const nextHead = changeSet.mapPos(selection.main.head, 1);

  view.dispatch({
    changes: changeSet,
    selection: { anchor: nextAnchor, head: nextHead },
    scrollIntoView: true,
  });

  return true;
}

/**
 * Continues a task item on Enter, or clears an empty task item prefix to exit the list.
 */
export function handleTodoEnter(view: EditorView): boolean {
  const { state } = view;
  const { selection, doc } = state;
  if (selection.ranges.length !== 1 || !selection.main.empty) return false;

  const head = selection.main.head;
  const line = doc.lineAt(head);
  const match = TASK_LINE_RE.exec(line.text);
  if (!match) return false;

  const [, indent, marker, , spaceAfter, body] = match;
  const prefixLength =
    indent.length + marker.length + 1 + 3 + spaceAfter.length;
  const prefixEnd = line.from + prefixLength;

  if (head < prefixEnd) return false;

  if (body.trim().length === 0) {
    view.dispatch({
      changes: { from: line.from, to: line.to, insert: "" },
      selection: { anchor: line.from },
      scrollIntoView: true,
    });
    return true;
  }

  const insert = `\n${indent}${marker} [ ] `;
  view.dispatch({
    changes: { from: head, to: head, insert },
    selection: { anchor: head + insert.length },
    scrollIntoView: true,
  });
  return true;
}

/**
 * Removes an empty task prefix (`- [ ] `) in one Backspace press.
 */
export function handleTodoBackspace(view: EditorView): boolean {
  const { state } = view;
  const { selection, doc } = state;
  if (selection.ranges.length !== 1 || !selection.main.empty) return false;

  const head = selection.main.head;
  const line = doc.lineAt(head);
  if (head !== line.to) return false;

  const match = TASK_LINE_RE.exec(line.text);
  if (!match) return false;

  const [, , , , , body] = match;
  if (body.length > 0) return false;

  view.dispatch({
    changes: { from: line.from, to: line.to, insert: "" },
    selection: { anchor: line.from },
    scrollIntoView: true,
  });
  return true;
}

/**
 * Checks whether the caret sits immediately after a leading `[] ` or `【】 ` shorthand.
 */
export function findTodoShorthandReplacement(
  state: EditorState
): { from: number; to: number; insert: string } | null {
  const { selection, doc } = state;
  if (selection.ranges.length !== 1 || !selection.main.empty) return null;

  const head = selection.main.head;
  const line = doc.lineAt(head);
  const beforeCursor = line.text.slice(0, head - line.from);
  const match = TODO_SHORTHAND_RE.exec(beforeCursor);
  if (!match) return null;

  const indent = match[1];
  return {
    from: line.from + indent.length,
    to: head,
    insert: "- [ ] ",
  };
}

/**
 * Automatically converts leading `[] `, `[ ] `, `【】 `, or `【 】 ` into `- [ ] `.
 * Uses both `inputHandler` (for direct typing in WebView2/browsers) and
 * `transactionFilter` (for IME composition commits).
 */
function createTodoShorthandExtension(): Extension {
  const inputHandler = EditorView.inputHandler.of((view, from, to, text) => {
    if (from !== to) return false;
    if (!/^[ \u00A0\u3000]$/.test(text) && !/[ \u00A0\u3000]$/.test(text)) {
      return false;
    }

    const line = view.state.doc.lineAt(from);
    const simulatedBeforeCursor = line.text.slice(0, from - line.from) + text;
    const match = TODO_SHORTHAND_RE.exec(simulatedBeforeCursor);
    if (!match) return false;

    const indent = match[1];
    const replaceFrom = line.from + indent.length;
    const insert = "- [ ] ";
    view.dispatch({
      changes: { from: replaceFrom, to, insert },
      selection: { anchor: replaceFrom + insert.length },
      scrollIntoView: true,
      userEvent: "input.type",
    });
    return true;
  });

  const imeFallbackFilter = EditorState.transactionFilter.of((tr) => {
    if (!tr.docChanged) return tr;
    if (
      tr.isUserEvent("undo") ||
      tr.isUserEvent("redo") ||
      tr.isUserEvent("sync")
    ) {
      return tr;
    }

    // Require an explicit user input event, or a tiny single-change insertion
    // ending with a space (covers WebView2 IME commits without userEvent).
    let singleSmallSpaceInsert = false;
    if (!tr.isUserEvent("input")) {
      let changeCount = 0;
      let valid = true;
      tr.changes.iterChanges((_fromA, _toA, _fromB, _toB, inserted) => {
        changeCount += 1;
        const text = inserted.toString();
        if (
          changeCount > 1 ||
          text.length === 0 ||
          text.length > 6 ||
          !/[ \u00A0\u3000]$/.test(text)
        ) {
          valid = false;
        }
      });
      singleSmallSpaceInsert = changeCount === 1 && valid;
      if (!singleSmallSpaceInsert) return tr;
    }

    const replacement = findTodoShorthandReplacement(tr.state);
    if (!replacement) return tr;

    return [
      tr,
      {
        changes: replacement,
        selection: { anchor: replacement.from + replacement.insert.length },
        scrollIntoView: true,
        sequential: true,
      },
    ];
  });

  return [inputHandler, imeFallbackFilter];
}

export function createTodoExtension(): Extension {
  return [
    keymap.of([
      {
        key: "Mod-l",
        run: toggleTodoOnSelection,
      },
      {
        key: "Enter",
        run: handleTodoEnter,
      },
      {
        key: "Backspace",
        run: handleTodoBackspace,
      },
    ]),
    createTodoShorthandExtension(),
  ];
}
