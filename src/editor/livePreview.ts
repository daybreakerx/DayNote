import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import { StateEffect } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import {
  createFrontmatterExtension,
  parseFrontmatterBlock,
} from "./frontmatter";
import { parseImagesInLine } from "./images";
import {
  buildWikilinkDecorations,
  isPositionInCode,
  normalizeWikilinkTitle,
} from "./wikilinks";

export interface LivePreviewOptions {
  onOpenLink?: (url: string) => void;
  onOpenWikilink?: (target: string) => void;
  /** Returns the lowercase-normalized set of existing note titles. */
  getExistingTitles?: () => ReadonlySet<string>;
  /** Resolves an image source (relative path or remote URL) to a renderable URL. */
  resolveImageSrc?: (src: string) => Promise<string | null>;
}

/** Lightweight effect used to force decoration recomputation (e.g. note list changes). */
export const refreshLivePreviewEffect = StateEffect.define<null>();

const EMPTY_TITLE_SET: ReadonlySet<string> = new Set<string>();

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

export interface HighlightMatch {
  from: number;
  to: number;
  contentFrom: number;
  contentTo: number;
}

/**
 * Finds inline `==highlighted text==` spans within a single line.
 * Skips escaped `\==`, empty `====`, and triple-or-more `===` sequences.
 */
export function parseHighlightsInLine(
  lineText: string,
  lineFrom: number
): HighlightMatch[] {
  const matches: HighlightMatch[] = [];
  const len = lineText.length;
  let i = 0;

  while (i < len - 3) {
    if (lineText[i] === "\\") {
      i += 2;
      continue;
    }
    if (
      lineText[i] === "=" &&
      lineText[i + 1] === "=" &&
      lineText[i + 2] !== "=" &&
      (i === 0 || lineText[i - 1] !== "=")
    ) {
      const start = i;
      const contentStart = i + 2;
      let j = contentStart;
      let foundEnd = -1;
      while (j < len - 1) {
        if (lineText[j] === "\\") {
          j += 2;
          continue;
        }
        if (
          lineText[j] === "=" &&
          lineText[j + 1] === "=" &&
          lineText[j + 2] !== "=" &&
          lineText[j - 1] !== "="
        ) {
          if (j > contentStart) {
            const inner = lineText.slice(contentStart, j);
            if (inner.trim().length > 0) {
              foundEnd = j;
              break;
            }
          }
          break;
        }
        j += 1;
      }
      if (foundEnd !== -1) {
        matches.push({
          from: lineFrom + start,
          to: lineFrom + foundEnd + 2,
          contentFrom: lineFrom + contentStart,
          contentTo: lineFrom + foundEnd,
        });
        i = foundEnd + 2;
        continue;
      }
    }
    i += 1;
  }

  return matches;
}

class HorizontalRuleWidget extends WidgetType {
  constructor(private readonly lineTo: number) {
    super();
  }

  eq(other: HorizontalRuleWidget): boolean {
    return other.lineTo === this.lineTo;
  }

  toDOM(view: EditorView): HTMLElement {
    const wrap = document.createElement("div");
    wrap.className = "cm-lp-hr";
    wrap.setAttribute("role", "separator");
    wrap.setAttribute("aria-label", "分割线");
    wrap.addEventListener("mousedown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      const pos = Math.max(0, Math.min(this.lineTo, view.state.doc.length));
      view.dispatch({
        selection: { anchor: pos },
        scrollIntoView: true,
      });
      view.focus();
    });
    return wrap;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

function buildHighlightDecorations(
  state: EditorState,
  visibleRanges: readonly { from: number; to: number }[],
  frontmatter: { from: number; to: number } | null,
  excludedRanges: readonly { from: number; to: number }[]
): Range<Decoration>[] {
  const decos: Range<Decoration>[] = [];
  const visitedLines = new Set<number>();

  for (const { from, to } of visibleRanges) {
    const startLine = state.doc.lineAt(from).number;
    const endLine = state.doc.lineAt(to).number;

    for (let lineNumber = startLine; lineNumber <= endLine; lineNumber += 1) {
      if (visitedLines.has(lineNumber)) continue;
      visitedLines.add(lineNumber);

      const line = state.doc.line(lineNumber);
      if (
        frontmatter &&
        line.from < frontmatter.to &&
        line.to > frontmatter.from
      ) {
        continue;
      }

      const matches = parseHighlightsInLine(line.text, line.from);
      for (const match of matches) {
        if (
          frontmatter &&
          match.from < frontmatter.to &&
          match.to > frontmatter.from
        ) {
          continue;
        }
        if (
          isPositionInCode(state, match.from) ||
          isPositionInCode(state, match.to - 1)
        ) {
          continue;
        }
        if (
          excludedRanges.some(
            (range) => match.from < range.to && match.to > range.from
          )
        ) {
          continue;
        }

        decos.push(
          Decoration.mark({ class: "cm-lp-highlight" }).range(
            match.from,
            match.to
          )
        );
        if (!selectionIntersects(state, match.from, match.to)) {
          decos.push(Decoration.replace({}).range(match.from, match.contentFrom));
          decos.push(Decoration.replace({}).range(match.contentTo, match.to));
        }
      }
    }
  }

  return decos;
}

interface ImageWidgetOptions {
  src: string;
  alt: string;
  width?: number;
  from: number;
  to: number;
  resolveImageSrc?: (src: string) => Promise<string | null>;
}

const DIRECT_IMAGE_SRC_RE = /^(?:https?:\/\/|data:image\/)/i;

class ImageWidget extends WidgetType {
  constructor(private readonly options: ImageWidgetOptions) {
    super();
  }

  eq(other: ImageWidget): boolean {
    return (
      other.options.src === this.options.src &&
      other.options.alt === this.options.alt &&
      other.options.width === this.options.width &&
      other.options.from === this.options.from &&
      other.options.to === this.options.to &&
      other.options.resolveImageSrc === this.options.resolveImageSrc
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const { src, alt, width, to, resolveImageSrc } = this.options;
    const wrap = document.createElement("div");
    wrap.className = "cm-lp-image-wrap is-loading";
    wrap.setAttribute("data-image-src", src);

    const loading = document.createElement("div");
    loading.className = "cm-lp-image-placeholder";
    loading.textContent = "正在加载图片…";
    wrap.appendChild(loading);

    // Clicking the preview moves the caret to the end of the raw Markdown
    // image syntax and focuses the editor so it can be inspected or edited.
    wrap.addEventListener("mousedown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      const pos = Math.max(0, Math.min(to, view.state.doc.length));
      view.dispatch({
        selection: { anchor: pos },
        scrollIntoView: true,
      });
      view.focus();
    });

    const isDisposed = () => wrap.dataset.lpDisposed === "1";

    const showError = () => {
      if (isDisposed()) return;
      wrap.classList.remove("is-loading", "is-loaded");
      wrap.classList.add("is-error");
      const error = document.createElement("div");
      error.className = "cm-lp-image-error";
      error.textContent = `无法加载图片：${src}`;
      wrap.replaceChildren(error);
    };

    const showImage = (resolved: string) => {
      if (isDisposed()) return;
      const img = document.createElement("img");
      img.className = "cm-lp-image";
      img.alt = alt || src;
      img.draggable = false;
      img.src = resolved;
      if (width !== undefined && Number.isFinite(width) && width > 0) {
        img.style.maxWidth = `min(100%, ${Math.round(width)}px)`;
      }
      img.addEventListener("error", () => showError(), { once: true });
      wrap.classList.remove("is-loading", "is-error");
      wrap.classList.add("is-loaded");
      wrap.replaceChildren(img);
    };

    if (!resolveImageSrc) {
      if (DIRECT_IMAGE_SRC_RE.test(src)) {
        showImage(src);
      } else {
        showError();
      }
      return wrap;
    }

    Promise.resolve()
      .then(() => resolveImageSrc(src))
      .then((resolved) => {
        if (isDisposed()) return;
        if (resolved) {
          showImage(resolved);
        } else {
          showError();
        }
      })
      .catch(() => showError());

    return wrap;
  }

  destroy(dom: HTMLElement): void {
    dom.dataset.lpDisposed = "1";
  }

  ignoreEvent(): boolean {
    return true;
  }
}

function buildImageDecorations(
  state: EditorState,
  visibleRanges: readonly { from: number; to: number }[],
  frontmatter: { from: number; to: number } | null,
  resolveImageSrc?: (src: string) => Promise<string | null>
): Range<Decoration>[] {
  const decos: Range<Decoration>[] = [];
  const visitedLines = new Set<number>();

  for (const { from, to } of visibleRanges) {
    const startLine = state.doc.lineAt(from).number;
    const endLine = state.doc.lineAt(to).number;

    for (let lineNumber = startLine; lineNumber <= endLine; lineNumber += 1) {
      if (visitedLines.has(lineNumber)) continue;
      visitedLines.add(lineNumber);

      const line = state.doc.line(lineNumber);
      if (
        frontmatter &&
        line.from < frontmatter.to &&
        line.to > frontmatter.from
      ) {
        continue;
      }

      const matches = parseImagesInLine(line.text, line.from);
      for (const match of matches) {
        if (
          frontmatter &&
          match.from < frontmatter.to &&
          match.to > frontmatter.from
        ) {
          continue;
        }
        if (selectionIntersects(state, match.from, match.to)) continue;
        if (
          isPositionInCode(state, match.from) ||
          isPositionInCode(state, match.to - 1)
        ) {
          continue;
        }

        decos.push(
          Decoration.replace({
            widget: new ImageWidget({
              src: match.src,
              alt: match.alt,
              width: match.width,
              from: match.from,
              to: match.to,
              resolveImageSrc,
            }),
          }).range(match.from, match.to)
        );
      }
    }
  }

  return decos;
}

function buildDecorations(
  view: EditorView,
  options: LivePreviewOptions
): DecorationSet {
  const { state } = view;
  const decos: Range<Decoration>[] = [];
  const tree = syntaxTree(state);

  const frontmatter = parseFrontmatterBlock(state.doc.toString());
  const frontmatterRange = frontmatter
    ? {
        from: frontmatter.from,
        to: state.doc.lineAt(
          Math.min(frontmatter.to, state.doc.length)
        ).to,
      }
    : null;

  const existingTitles = options.getExistingTitles?.() ?? EMPTY_TITLE_SET;
  const hasNote = (target: string): boolean =>
    existingTitles.has(normalizeWikilinkTitle(target));

  for (const { from, to } of view.visibleRanges) {
    tree.iterate({
      from,
      to,
      enter(node) {
        const name = node.name;

        // Never apply Markdown live preview decorations inside Frontmatter.
        if (frontmatterRange && node.from < frontmatterRange.to) {
          return;
        }

        // Inline images are rendered by line-level parsing below. Skip
        // descending into Image nodes so inner syntax (such as the fake Link
        // Lezer creates for `![[foo.png]]` or emphasis inside alt text) can
        // never produce overlapping replace decorations.
        if (name === "Image") {
          return false;
        }

        // 1. Interactive task checkboxes: `- [ ] ` / `- [x] `
        if (name === "TaskMarker") {
          const text = state.sliceDoc(node.from, node.to);
          const checked = text.toLowerCase() === "[x]";
          const line = state.doc.lineAt(node.from);
          if (checked) {
            const markFrom = Math.min(node.to + 1, line.to);
            if (markFrom < line.to) {
              decos.push(
                Decoration.mark({ class: "cm-lp-task-done" }).range(
                  markFrom,
                  line.to
                )
              );
            }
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

        // 4.5 Horizontal Rule (`---`, `***`, `___`)
        if (name === "HorizontalRule") {
          const line = state.doc.lineAt(node.from);
          decos.push(
            Decoration.line({ class: "cm-lp-hr-line" }).range(line.from)
          );
          if (!selectionIntersects(state, line.from, line.to)) {
            decos.push(
              Decoration.replace({
                widget: new HorizontalRuleWidget(line.to),
              }).range(node.from, node.to)
            );
          }
          return false;
        }

        // 5. Links: [label](url)
        if (name === "Link") {
          if (node.node.parent?.name === "Image") return;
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
                    ? { "data-href": rawUrl }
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

  const imageDecos = buildImageDecorations(
    state,
    view.visibleRanges,
    frontmatterRange,
    options.resolveImageSrc
  );
  const imageRanges = imageDecos.map((deco) => ({
    from: deco.from,
    to: deco.to,
  }));

  const wikilinkDecos = buildWikilinkDecorations({
    state,
    visibleRanges: view.visibleRanges,
    frontmatter: frontmatterRange,
    hasNote,
  });
  const filteredWikilinkDecos =
    imageRanges.length === 0
      ? wikilinkDecos
      : wikilinkDecos.filter(
          (deco) =>
            !imageRanges.some(
              (range) => deco.from < range.to && deco.to > range.from
            )
        );

  const highlightExcludedRanges = [
    ...imageRanges,
    ...filteredWikilinkDecos.map((deco) => ({ from: deco.from, to: deco.to })),
  ];
  const highlightDecos = buildHighlightDecorations(
    state,
    view.visibleRanges,
    frontmatterRange,
    highlightExcludedRanges
  );

  decos.push(...filteredWikilinkDecos);
  decos.push(...imageDecos);
  decos.push(...highlightDecos);

  return Decoration.set(decos, true);
}

export function createLivePreviewExtension(
  onOpenLinkOrOptions?: ((url: string) => void) | LivePreviewOptions,
  onOpenWikilink?: (target: string) => void,
  getExistingTitles?: () => ReadonlySet<string>
): Extension {
  const options: LivePreviewOptions =
    typeof onOpenLinkOrOptions === "function"
      ? {
          onOpenLink: onOpenLinkOrOptions,
          onOpenWikilink,
          getExistingTitles,
        }
      : onOpenLinkOrOptions ?? {};

  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildDecorations(view, options);
      }

      update(update: ViewUpdate) {
        const refreshed = update.transactions.some((transaction) =>
          transaction.effects.some((effect) =>
            effect.is(refreshLivePreviewEffect)
          )
        );
        if (
          update.docChanged ||
          update.viewportChanged ||
          update.selectionSet ||
          refreshed
        ) {
          this.decorations = buildDecorations(update.view, options);
        }
      }
    },
    {
      decorations: (v) => v.decorations,
    }
  );

  const linkHandler = EditorView.domEventHandlers({
    mousedown(event) {
      const target = event.target as HTMLElement | null;

      // Wikilink click (rendered Live Preview state, no Alt): open/create note.
      if (!event.altKey) {
        const wikilinkEl = target?.closest<HTMLElement>("[data-wikilink]");
        const wikilinkTarget = wikilinkEl?.dataset.wikilink;
        if (wikilinkTarget && options.onOpenWikilink) {
          event.preventDefault();
          options.onOpenWikilink(wikilinkTarget);
          return true;
        }
      }

      if (
        !options.onOpenLink ||
        !(event.ctrlKey || event.metaKey)
      ) {
        return false;
      }
      const linkEl = target?.closest<HTMLElement>("[data-href]");
      const href = linkEl?.dataset.href;
      if (href && isSafeHttpUrl(href)) {
        event.preventDefault();
        options.onOpenLink(href);
        return true;
      }
      return false;
    },
  });

  return [plugin, linkHandler, createFrontmatterExtension(options.onOpenWikilink)];
}

export const livePreviewExtension = createLivePreviewExtension();
