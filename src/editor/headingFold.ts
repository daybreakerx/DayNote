import {
  codeFolding,
  foldEffect,
  foldedRanges,
  foldService,
  unfoldEffect,
} from "@codemirror/language";
import {
  Annotation,
  type EditorState,
  type Extension,
  type Range,
  type Text,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { parseFrontmatterBlock } from "./frontmatter";

export interface MarkdownHeadingSection {
  lineNumber: number;
  level: number;
  text: string;
  /** Stable heading fingerprint persisted in `.daynote/meta.json` (`level:text#occurrence`). */
  fingerprint: string;
  lineFrom: number;
  lineTo: number;
  /** End of the heading line (start of fold range). */
  foldFrom: number;
  /** End offset of the collapsible section (equals `foldFrom` when empty/not foldable). */
  foldTo: number;
  foldable: boolean;
}

/** Annotation marking programmatic fold restoration so it does not loop back into persistence. */
export const externalFoldSyncAnnotation = Annotation.define<boolean>();

const ATX_HEADING_RE = /^(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/;
const FENCE_OPEN_RE = /^[ \t]{0,3}(`{3,}|~{3,})/;

/**
 * Parses ATX Markdown headings and computes their collapsible section ranges and
 * stable fingerprints while skipping YAML Frontmatter and fenced code blocks.
 */
export function parseMarkdownHeadings(doc: Text): MarkdownHeadingSection[] {
  const fullText = doc.toString();
  const frontmatter = parseFrontmatterBlock(fullText);
  const frontmatterEndLine = frontmatter
    ? doc.lineAt(Math.min(frontmatter.to, doc.length)).number
    : 0;

  interface RawHeading {
    lineNumber: number;
    level: number;
    text: string;
    fingerprint: string;
    lineFrom: number;
    lineTo: number;
  }

  const rawHeadings: RawHeading[] = [];
  const occurrences = new Map<string, number>();

  let inFence = false;
  let fenceChar = "";
  let fenceLen = 0;

  for (let lineNumber = 1; lineNumber <= doc.lines; lineNumber += 1) {
    if (lineNumber <= frontmatterEndLine) continue;
    const line = doc.line(lineNumber);
    const text = line.text;

    if (inFence) {
      const closeRe = new RegExp(`^[ \\t]{0,3}${fenceChar}{${fenceLen},}[ \\t]*$`);
      if (closeRe.test(text)) {
        inFence = false;
        fenceChar = "";
        fenceLen = 0;
      }
      continue;
    }

    const fenceMatch = FENCE_OPEN_RE.exec(text);
    if (fenceMatch) {
      inFence = true;
      fenceChar = fenceMatch[1][0];
      fenceLen = fenceMatch[1].length;
      continue;
    }

    const match = ATX_HEADING_RE.exec(text);
    if (!match) continue;

    const level = match[1].length;
    const headingText = match[2].trim();
    const baseKey = `${level}:${headingText}`;
    const count = occurrences.get(baseKey) ?? 0;
    occurrences.set(baseKey, count + 1);

    rawHeadings.push({
      lineNumber,
      level,
      text: headingText,
      fingerprint: `${baseKey}#${count}`,
      lineFrom: line.from,
      lineTo: line.to,
    });
  }

  return rawHeadings.map((heading, idx) => {
    let endLineNumber = doc.lines;
    for (let nextIdx = idx + 1; nextIdx < rawHeadings.length; nextIdx += 1) {
      if (rawHeadings[nextIdx].level <= heading.level) {
        endLineNumber = rawHeadings[nextIdx].lineNumber - 1;
        break;
      }
    }

    // Trim trailing blank lines only if there is at least one content line,
    // keeping a clean boundary before the next sibling heading.
    let foldEndLine = endLineNumber;
    while (
      foldEndLine > heading.lineNumber &&
      doc.line(foldEndLine).text.trim().length === 0
    ) {
      foldEndLine -= 1;
    }

    const foldFrom = heading.lineTo;
    const foldTo =
      foldEndLine > heading.lineNumber ? doc.line(foldEndLine).to : foldFrom;

    return {
      ...heading,
      foldFrom,
      foldTo,
      foldable: foldTo > foldFrom,
    };
  });
}

function isRangeFolded(state: EditorState, from: number, to: number): boolean {
  let matched = false;
  foldedRanges(state).between(from, to, (rFrom, rTo) => {
    if (rFrom === from && rTo === to) {
      matched = true;
    }
  });
  return matched;
}

/**
 * Extracts the ordered list of currently folded heading fingerprints from editor state.
 */
export function collectFoldedHeadingFingerprints(state: EditorState): string[] {
  const headings = parseMarkdownHeadings(state.doc);
  const result: string[] = [];
  for (const heading of headings) {
    if (!heading.foldable) continue;
    if (isRangeFolded(state, heading.foldFrom, heading.foldTo)) {
      result.push(heading.fingerprint);
    }
  }
  return result;
}

/**
 * Applies a persisted list of folded heading fingerprints to an EditorView.
 */
export function applyFoldedHeadingFingerprints(
  view: EditorView,
  fingerprints: readonly string[]
): void {
  if (!fingerprints || fingerprints.length === 0) return;
  const targetSet = new Set(fingerprints);
  const headings = parseMarkdownHeadings(view.state.doc);
  const effects = headings
    .filter((heading) => heading.foldable && targetSet.has(heading.fingerprint))
    .map((heading) =>
      foldEffect.of({ from: heading.foldFrom, to: heading.foldTo })
    );

  if (effects.length === 0) return;
  view.dispatch({
    effects,
    annotations: externalFoldSyncAnnotation.of(true),
  });
}

class HeadingFoldToggleWidget extends WidgetType {
  constructor(
    private readonly folded: boolean,
    private readonly foldFrom: number,
    private readonly foldTo: number
  ) {
    super();
  }

  eq(other: HeadingFoldToggleWidget): boolean {
    return (
      other.folded === this.folded &&
      other.foldFrom === this.foldFrom &&
      other.foldTo === this.foldTo
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = `cm-heading-fold-toggle${this.folded ? " is-folded" : ""}`;
    button.setAttribute("aria-label", this.folded ? "展开标题内容" : "折叠标题内容");
    button.setAttribute("aria-expanded", String(!this.folded));
    button.title = this.folded ? "展开" : "折叠";
    button.innerHTML =
      '<svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M3 4.5L6 7.5L9 4.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';

    button.addEventListener("mousedown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      const effect = this.folded
        ? unfoldEffect.of({ from: this.foldFrom, to: this.foldTo })
        : foldEffect.of({ from: this.foldFrom, to: this.foldTo });
      view.dispatch({ effects: effect });
    });

    return button;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

function buildHeadingToggleDecorations(view: EditorView): DecorationSet {
  const { state } = view;
  const headings = parseMarkdownHeadings(state.doc);
  if (headings.length === 0) return Decoration.none;

  const decos: Range<Decoration>[] = [];
  for (const heading of headings) {
    if (!heading.foldable) continue;
    const isVisible = view.visibleRanges.some(
      (range) => heading.lineTo >= range.from && heading.lineFrom <= range.to
    );
    if (!isVisible) continue;

    const folded = isRangeFolded(state, heading.foldFrom, heading.foldTo);
    decos.push(
      Decoration.widget({
        widget: new HeadingFoldToggleWidget(
          folded,
          heading.foldFrom,
          heading.foldTo
        ),
        side: -1,
      }).range(heading.lineFrom)
    );
  }

  return Decoration.set(decos, true);
}

export interface HeadingFoldOptions {
  onFoldedHeadingsChange?: (fingerprints: string[]) => void;
}

export function createHeadingFoldExtension(
  options: HeadingFoldOptions = {}
): Extension {
  const headingFoldService = foldService.of((state, lineStart) => {
    const lineNumber = state.doc.lineAt(lineStart).number;
    const headings = parseMarkdownHeadings(state.doc);
    const match = headings.find(
      (heading) => heading.lineNumber === lineNumber && heading.foldable
    );
    if (!match) return null;
    return { from: match.foldFrom, to: match.foldTo };
  });

  const folding = codeFolding({
    placeholderDOM(view, onclick) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "cm-heading-fold-placeholder";
      btn.textContent = "···";
      btn.setAttribute("aria-label", "展开已折叠内容");
      btn.title = "点击展开";
      btn.addEventListener("mousedown", (event) => {
        event.preventDefault();
        event.stopPropagation();
        onclick(event);
        view.focus();
      });
      return btn;
    },
  });

  const togglePlugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildHeadingToggleDecorations(view);
      }

      update(update: ViewUpdate) {
        const foldChanged = update.transactions.some((tr) =>
          tr.effects.some(
            (effect) => effect.is(foldEffect) || effect.is(unfoldEffect)
          )
        );
        if (update.docChanged || update.viewportChanged || foldChanged) {
          this.decorations = buildHeadingToggleDecorations(update.view);
        }
      }
    },
    {
      decorations: (v) => v.decorations,
    }
  );

  let lastEmittedKey: string | null = null;
  const persistenceListener = EditorView.updateListener.of((update) => {
    if (!options.onFoldedHeadingsChange) return;
    const isExternal =
      update.transactions.length > 0 &&
      update.transactions.every((tr) =>
        Boolean(tr.annotation(externalFoldSyncAnnotation))
      );
    if (isExternal) return;

    const foldChanged = update.transactions.some((tr) =>
      tr.effects.some(
        (effect) => effect.is(foldEffect) || effect.is(unfoldEffect)
      )
    );
    if (!foldChanged) return;

    const nextFingerprints = collectFoldedHeadingFingerprints(update.state);
    const nextKey = nextFingerprints.join("\u0000");
    if (nextKey === lastEmittedKey) return;
    lastEmittedKey = nextKey;
    options.onFoldedHeadingsChange(nextFingerprints);
  });

  return [headingFoldService, folding, togglePlugin, persistenceListener];
}
