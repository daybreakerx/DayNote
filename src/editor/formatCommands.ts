import {
  EditorSelection,
  type ChangeSpec,
  type Extension,
  type SelectionRange,
} from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";

const URL_RE = /^https?:\/\/[^\s]+$/i;

function isExactSingleAsteriskBoundary(
  docText: string,
  from: number,
  to: number
): boolean {
  const hasBefore = from >= 1 && docText[from - 1] === "*";
  const hasAfter = to < docText.length && docText[to] === "*";
  if (!hasBefore || !hasAfter) return false;
  // Avoid mistaking `**bold**` for `*italic*`, while allowing `***bold italic***`.
  const doubleBefore = from >= 2 && docText[from - 2] === "*";
  const tripleBefore = from >= 3 && docText[from - 3] === "*";
  const doubleAfter = to + 1 < docText.length && docText[to + 1] === "*";
  const tripleAfter = to + 2 < docText.length && docText[to + 2] === "*";
  if (doubleBefore && !tripleBefore && doubleAfter && !tripleAfter) {
    return false;
  }
  return true;
}

function hasOuterMarker(
  docText: string,
  from: number,
  to: number,
  marker: string
): boolean {
  const len = marker.length;
  if (from < len || to + len > docText.length) return false;
  if (
    docText.slice(from - len, from) !== marker ||
    docText.slice(to, to + len) !== marker
  ) {
    return false;
  }
  if (marker === "*") {
    return isExactSingleAsteriskBoundary(docText, from, to);
  }
  return true;
}

function hasInnerMarker(selected: string, marker: string): boolean {
  const len = marker.length;
  if (selected.length < len * 2) return false;
  if (!selected.startsWith(marker) || !selected.endsWith(marker)) return false;
  const inner = selected.slice(len, selected.length - len);
  if (inner.includes(marker)) return false;
  if (marker === "*") {
    // Do not strip `**foo**` when toggling `*` (italic); `***foo***` is valid.
    const startsDouble = selected.startsWith("**");
    const endsDouble = selected.endsWith("**");
    const startsTriple = selected.startsWith("***");
    const endsTriple = selected.endsWith("***");
    if (startsDouble && endsDouble && !(startsTriple && endsTriple)) {
      return false;
    }
  }
  return true;
}

/**
 * Toggles an inline Markdown wrapper (`**`, `*`, `~~`, `==`, `` ` ``) across
 * all active selection ranges:
 * - If the range (or its immediate surrounding text) is already wrapped with
 *   `marker`, strips the wrapper.
 * - If the range is empty and not wrapped, inserts `marker + marker` and places
 *   the caret in the middle.
 * - Otherwise wraps the selected text with `marker`.
 */
export function toggleInlineWrap(view: EditorView, marker: string): boolean {
  const { state } = view;
  const docText = state.doc.toString();
  const len = marker.length;

  const transaction = state.changeByRange((range: SelectionRange) => {
    const { from, to, empty } = range;

    // 1. Empty caret sitting right inside an empty pair `**|**` -> remove both markers.
    if (empty && hasOuterMarker(docText, from, to, marker)) {
      return {
        changes: { from: from - len, to: to + len, insert: "" },
        range: EditorSelection.cursor(from - len),
      };
    }

    // 2. Non-empty selection already surrounded outside by `marker` -> unwrap outside.
    if (!empty && hasOuterMarker(docText, from, to, marker)) {
      const changes: ChangeSpec[] = [
        { from: from - len, to: from, insert: "" },
        { from: to, to: to + len, insert: "" },
      ];
      return {
        changes,
        range: EditorSelection.range(from - len, to - len),
      };
    }

    // 3. Non-empty selection includes `marker` at both ends -> unwrap inside.
    if (!empty) {
      const selected = docText.slice(from, to);
      if (hasInnerMarker(selected, marker)) {
        const inner = selected.slice(len, selected.length - len);
        return {
          changes: { from, to, insert: inner },
          range: EditorSelection.range(from, from + inner.length),
        };
      }
      const wrapped = `${marker}${selected}${marker}`;
      return {
        changes: { from, to, insert: wrapped },
        range: EditorSelection.range(from + len, from + len + selected.length),
      };
    }

    // 4. Empty selection -> insert paired markers with caret in the middle.
    return {
      changes: { from, to, insert: `${marker}${marker}` },
      range: EditorSelection.cursor(from + len),
    };
  });

  view.dispatch(
    state.update(transaction, {
      scrollIntoView: true,
      userEvent: "input.format",
    })
  );
  return true;
}

/**
 * Inserts or wraps a Markdown link (`[label](url)`):
 * - Selected HTTP(S) URL -> `[](selectedUrl)` with caret inside `[]`
 * - Selected plain text -> `[selected](url)` with `url` selected for quick typing
 * - Empty selection -> `[](url)` with caret inside `[]`
 */
export function insertMarkdownLink(view: EditorView): boolean {
  const { state } = view;
  const docText = state.doc.toString();

  const transaction = state.changeByRange((range: SelectionRange) => {
    const { from, to, empty } = range;
    if (empty) {
      return {
        changes: { from, to, insert: "[](url)" },
        range: EditorSelection.cursor(from + 1),
      };
    }

    const selected = docText.slice(from, to);
    const trimmed = selected.trim();
    if (URL_RE.test(trimmed)) {
      return {
        changes: { from, to, insert: `[](${trimmed})` },
        range: EditorSelection.cursor(from + 1),
      };
    }

    const insert = `[${selected}](url)`;
    const urlStart = from + 1 + selected.length + 2;
    return {
      changes: { from, to, insert },
      range: EditorSelection.range(urlStart, urlStart + 3),
    };
  });

  view.dispatch(
    state.update(transaction, {
      scrollIntoView: true,
      userEvent: "input.format",
    })
  );
  return true;
}

export function createFormatCommandsExtension(): Extension {
  return keymap.of([
    {
      key: "Mod-b",
      run: (view) => toggleInlineWrap(view, "**"),
    },
    {
      key: "Mod-i",
      run: (view) => toggleInlineWrap(view, "*"),
    },
    {
      key: "Mod-Shift-x",
      run: (view) => toggleInlineWrap(view, "~~"),
    },
    {
      key: "Mod-Shift-h",
      run: (view) => toggleInlineWrap(view, "=="),
    },
    {
      key: "Mod-e",
      run: (view) => toggleInlineWrap(view, "`"),
    },
    {
      key: "Mod-k",
      run: insertMarkdownLink,
    },
  ]);
}
