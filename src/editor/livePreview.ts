import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";

/**
 * Checks whether any selection cursor/range intersects [from, to].
 * When true, we reveal raw Markdown syntax (Obsidian Live Preview behavior).
 */
export function selectionIntersects(
  state: EditorState,
  from: number,
  to: number
): boolean {
  for (const range of state.selection.ranges) {
    if (range.from <= to && range.to >= from) {
      return true;
    }
  }
  return false;
}

/**
 * Pure helper to toggle a Markdown task marker (`[ ]` <-> `[x]`) at a given offset.
 */
export function toggleTaskMarkerText(marker: string): string {
  return marker.toLowerCase() === "[x]" ? "[ ]" : "[x]";
}

/**
 * Validates whether a URL is a safe external HTTP/HTTPS link.
 */
export function isSafeHttpUrl(url: string): boolean {
  const trimmed = url.trim();
  return /^https?:\/\/[^\s]+$/i.test(trimmed);
}

class CheckboxWidget extends WidgetType {
  constructor(
    private readonly checked: boolean,
    private readonly from: number,
    private readonly to: number
  ) {
    super();
  }

  eq(other: CheckboxWidget): boolean {
    return (
      other.checked === this.checked &&
      other.from === this.from &&
      other.to === this.to
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = this.checked;
    input.className = "cm-lp-checkbox";
    input.setAttribute("aria-label", this.checked ? "已完成" : "待办事项");
    input.addEventListener("mousedown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const current = view.state.sliceDoc(this.from, this.to);
      view.dispatch({
        changes: {
          from: this.from,
          to: this.to,
          insert: toggleTaskMarkerText(current),
        },
      });
    });
    return input;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

function buildDecorations(view: EditorView): DecorationSet {
  const { state } = view;
  const decos: Range<Decoration>[] = [];
  const tree = syntaxTree(state);

  for (const { from, to } of view.visibleRanges) {
    tree.iterate({
      from,
      to,
      enter(node) {
        const name = node.name;

        // 1. Interactive task checkboxes: `- [ ] ` / `- [x] `
        if (name === "TaskMarker") {
          const text = state.sliceDoc(node.from, node.to);
          const checked = text.toLowerCase() === "[x]";
          const line = state.doc.lineAt(node.from);
          if (checked) {
            decos.push(
              Decoration.mark({ class: "cm-lp-task-done" }).range(
                Math.min(node.to + 1, line.to),
                line.to
              )
            );
          }
          // When cursor is not touching the marker or leading list bullet, replace `- [ ]` cleanly with checkbox
          const listItem = node.node.parent?.parent;
          const listMark = listItem?.getChild("ListMark");
          const replaceFrom =
            listMark && listMark.to <= node.from ? listMark.from : node.from;
          if (!selectionIntersects(state, replaceFrom, node.to)) {
            decos.push(
              Decoration.replace({
                widget: new CheckboxWidget(checked, node.from, node.to),
              }).range(replaceFrom, node.to)
            );
          }
          return;
        }

        // 2. Headings (# .. ######)
        if (name.startsWith("ATXHeading")) {
          const level = name.slice("ATXHeading".length);
          const line = state.doc.lineAt(node.from);
          decos.push(
            Decoration.line({ class: `cm-lp-heading cm-lp-h${level}` }).range(
              line.from
            )
          );
          if (!selectionIntersects(state, line.from, line.to)) {
            const mark = node.node.getChild("HeaderMark");
            if (mark) {
              const hideTo =
                state.sliceDoc(mark.to, mark.to + 1) === " "
                  ? mark.to + 1
                  : mark.to;
              decos.push(Decoration.replace({}).range(mark.from, hideTo));
            }
          }
          return;
        }

        // 3. Blockquotes (> ...)
        if (name === "Blockquote") {
          const startLine = state.doc.lineAt(node.from).number;
          const endLine = state.doc.lineAt(node.to).number;
          for (let ln = startLine; ln <= endLine; ln += 1) {
            const line = state.doc.line(ln);
            decos.push(Decoration.line({ class: "cm-lp-quote" }).range(line.from));
          }
          return;
        }

        if (name === "QuoteMark") {
          const line = state.doc.lineAt(node.from);
          if (!selectionIntersects(state, line.from, line.to)) {
            const hideTo =
              state.sliceDoc(node.to, node.to + 1) === " "
                ? node.to + 1
                : node.to;
            decos.push(Decoration.replace({}).range(node.from, hideTo));
          }
          return;
        }

        // 4. Inline formatting: Strong, Emphasis, Strikethrough, InlineCode
        if (
          name === "StrongEmphasis" ||
          name === "Emphasis" ||
          name === "Strikethrough" ||
          name === "InlineCode"
        ) {
          const cls =
            name === "StrongEmphasis"
              ? "cm-lp-strong"
              : name === "Emphasis"
                ? "cm-lp-em"
                : name === "Strikethrough"
                  ? "cm-lp-strike"
                  : "cm-lp-code";

          decos.push(Decoration.mark({ class: cls }).range(node.from, node.to));

          if (!selectionIntersects(state, node.from, node.to)) {
            const markName =
              name === "InlineCode"
                ? "CodeMark"
                : name === "Strikethrough"
                  ? "StrikethroughMark"
                  : "EmphasisMark";
            const marks = node.node.getChildren(markName);
            for (const m of marks) {
              decos.push(Decoration.replace({}).range(m.from, m.to));
            }
          }
          return;
        }

        // 5. Links: [label](url)
        if (name === "Link") {
          const active = selectionIntersects(state, node.from, node.to);
          if (!active) {
            const marks = node.node.getChildren("LinkMark");
            const urlNode = node.node.getChild("URL");
            if (marks.length >= 2 && urlNode) {
              const openBracket = marks[0];
              const closeBracket = marks[1];
              const rawUrl = state.sliceDoc(urlNode.from, urlNode.to);
              decos.push(
                Decoration.replace({}).range(openBracket.from, openBracket.to)
              );
              decos.push(
                Decoration.mark({
                  class: "cm-lp-link",
                  attributes: isSafeHttpUrl(rawUrl)
                    ? { "data-href": rawUrl, title: `Ctrl+点击打开 ${rawUrl}` }
                    : undefined,
                }).range(openBracket.to, closeBracket.from)
              );
              decos.push(
                Decoration.replace({}).range(closeBracket.from, node.to)
              );
            }
          }
        }
      },
    });
  }

  return Decoration.set(decos, true);
}

export function createLivePreviewExtension(
  onOpenLink?: (url: string) => void
): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildDecorations(view);
      }

      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.viewportChanged ||
          update.selectionSet
        ) {
          this.decorations = buildDecorations(update.view);
        }
      }
    },
    {
      decorations: (v) => v.decorations,
    }
  );

  const linkHandler = EditorView.domEventHandlers({
    mousedown(event) {
      if (!onOpenLink || !(event.ctrlKey || event.metaKey)) return false;
      const target = event.target as HTMLElement | null;
      const linkEl = target?.closest<HTMLElement>("[data-href]");
      const href = linkEl?.dataset.href;
      if (href && isSafeHttpUrl(href)) {
        event.preventDefault();
        onOpenLink(href);
        return true;
      }
      return false;
    },
  });

  return [plugin, linkHandler];
}

export const livePreviewExtension = createLivePreviewExtension();
