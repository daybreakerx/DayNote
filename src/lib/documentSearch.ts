import { StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";

export interface SearchMatch {
  from: number;
  to: number;
}

export interface SearchHighlightState {
  matches: SearchMatch[];
  activeIndex: number;
}

/**
 * Finds all non-overlapping literal occurrences of `query` in `text`.
 */
export function findAllMatches(
  text: string,
  query: string,
  caseSensitive: boolean
): SearchMatch[] {
  if (!query) return [];
  const haystack = caseSensitive ? text : text.toLowerCase();
  const needle = caseSensitive ? query : query.toLowerCase();
  const step = needle.length;
  if (step === 0) return [];

  const matches: SearchMatch[] = [];
  let cursor = 0;
  while (cursor <= haystack.length - step) {
    const idx = haystack.indexOf(needle, cursor);
    if (idx === -1) break;
    matches.push({ from: idx, to: idx + step });
    cursor = idx + step;
  }
  return matches;
}

export function wrapMatchIndex(current: number, delta: number, total: number): number {
  if (total <= 0) return -1;
  if (current < 0) return delta >= 0 ? 0 : total - 1;
  return (((current + delta) % total) + total) % total;
}

export function replaceAllOccurrences(
  text: string,
  query: string,
  replacement: string,
  caseSensitive: boolean
): { nextText: string; count: number } {
  const matches = findAllMatches(text, query, caseSensitive);
  if (matches.length === 0) {
    return { nextText: text, count: 0 };
  }
  let out = "";
  let last = 0;
  for (const m of matches) {
    out += text.slice(last, m.from) + replacement;
    last = m.to;
  }
  out += text.slice(last);
  return { nextText: out, count: matches.length };
}

export const setSearchHighlightsEffect = StateEffect.define<SearchHighlightState>();

const matchMark = Decoration.mark({ class: "dn-doc-search-match" });
const activeMatchMark = Decoration.mark({ class: "dn-doc-search-match-active" });

function buildDecorationSet(
  docLen: number,
  state: SearchHighlightState
): DecorationSet {
  if (state.matches.length === 0) return Decoration.none;
  const ranges = [];
  for (let i = 0; i < state.matches.length; i += 1) {
    const m = state.matches[i];
    if (m.from < 0 || m.to > docLen || m.from >= m.to) continue;
    ranges.push(
      (i === state.activeIndex ? activeMatchMark : matchMark).range(m.from, m.to)
    );
  }
  return Decoration.set(ranges, true);
}

const searchHighlightField = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(decorations, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setSearchHighlightsEffect)) {
        return buildDecorationSet(tr.state.doc.length, effect.value);
      }
    }
    if (tr.docChanged) {
      return decorations.map(tr.changes);
    }
    return decorations;
  },
  provide: (field) => EditorView.decorations.from(field),
});

export function createSearchHighlightExtension(): Extension {
  return [searchHighlightField];
}

/**
 * Collects DOM `Range` matches across text nodes inside `container` for Reading Mode search.
 */
export function findReadingDomRanges(
  container: HTMLElement,
  query: string,
  caseSensitive: boolean
): Range[] {
  if (!query) return [];
  const needle = caseSensitive ? query : query.toLowerCase();
  const step = needle.length;
  if (step === 0) return [];

  const ranges: Range[] = [];
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    const raw = node.textContent ?? "";
    if (raw.length >= step) {
      const hay = caseSensitive ? raw : raw.toLowerCase();
      let cursor = 0;
      while (cursor <= hay.length - step) {
        const idx = hay.indexOf(needle, cursor);
        if (idx === -1) break;
        const range = document.createRange();
        range.setStart(node, idx);
        range.setEnd(node, idx + step);
        ranges.push(range);
        cursor = idx + step;
      }
    }
    node = walker.nextNode();
  }
  return ranges;
}

type HighlightRegistryLike = {
  set(name: string, highlight: unknown): void;
  delete(name: string): void;
};

/**
 * Applies native CSS Custom Highlight API highlights (supported in WebView2/Chromium)
 * without mutating React's rendered DOM.
 */
export function applyReadingDomHighlights(
  ranges: Range[],
  activeIndex: number
): void {
  if (typeof window === "undefined") return;
  const cssObj = (window as unknown as { CSS?: { highlights?: HighlightRegistryLike } }).CSS;
  const HighlightCtor = (window as unknown as { Highlight?: new (...r: Range[]) => unknown })
    .Highlight;
  if (!cssObj?.highlights || !HighlightCtor) return;

  if (ranges.length === 0) {
    cssObj.highlights.delete("daynote-search");
    cssObj.highlights.delete("daynote-search-active");
    return;
  }

  const others = ranges.filter((_, idx) => idx !== activeIndex);
  if (others.length > 0) {
    cssObj.highlights.set("daynote-search", new HighlightCtor(...others));
  } else {
    cssObj.highlights.delete("daynote-search");
  }

  const active = ranges[activeIndex];
  if (active) {
    cssObj.highlights.set("daynote-search-active", new HighlightCtor(active));
  } else {
    cssObj.highlights.delete("daynote-search-active");
  }
}

export function clearReadingDomHighlights(): void {
  applyReadingDomHighlights([], -1);
}
