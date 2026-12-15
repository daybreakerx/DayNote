import { syntaxTree } from "@codemirror/language";
import type { EditorState, Range } from "@codemirror/state";
import type { SyntaxNode, Tree } from "@lezer/common";
import { Decoration } from "@codemirror/view";

export interface WikilinkMatch {
  from: number;
  to: number;
  target: string;
  heading: string;
  alias: string;
  displayText: string;
  raw: string;
}

export interface WikilinkQuery {
  from: number;
  to: number;
  query: string;
}

export interface WikilinkCompletionItem {
  label: string;
  title: string;
  isNew: boolean;
}

export interface WikilinkDecorationOptions {
  state: EditorState;
  visibleRanges: readonly { from: number; to: number }[];
  frontmatter?: { from: number; to: number } | null;
  hasNote?: (target: string) => boolean;
}

const CODE_NODE_NAMES = new Set(["InlineCode", "FencedCode", "CodeBlock"]);

/**
 * Parses Obsidian wikilinks inside a single line of Markdown.
 *
 * Supports `[[target]]`, `[[target|alias]]`, `[[target#heading]]` and
 * `[[target#heading|alias]]`. Embedded files (`![[...]]`), empty links
 * (`[[]]` / `[[   ]]`) and cross-line syntax are intentionally ignored.
 */
export function parseWikilinksInLine(
  text: string,
  lineFrom: number
): WikilinkMatch[] {
  const matches: WikilinkMatch[] = [];
  const re = /\[\[([^\[\]\n]+?)\]\]/g;
  let match: RegExpExecArray | null = re.exec(text);

  while (match !== null) {
    const raw = match[0];
    const start = match.index;
    const embedded = start > 0 && text[start - 1] === "!";
    if (!embedded) {
      const inner = match[1];
      if (inner.trim().length > 0) {
        const pipeIndex = inner.indexOf("|");
        const targetPartRaw =
          pipeIndex >= 0 ? inner.slice(0, pipeIndex) : inner;
        const alias =
          pipeIndex >= 0 ? inner.slice(pipeIndex + 1).trim() : "";
        const targetPart = targetPartRaw.trim();

        if (targetPart.length > 0) {
          const hashIndex = targetPart.indexOf("#");
          const target =
            hashIndex >= 0
              ? targetPart.slice(0, hashIndex).trim()
              : targetPart;
          const heading =
            hashIndex >= 0 ? targetPart.slice(hashIndex + 1).trim() : "";

          if (target.length > 0) {
            const displayText =
              alias || (heading ? `${target} › ${heading}` : target);
            matches.push({
              from: lineFrom + start,
              to: lineFrom + start + raw.length,
              target,
              heading,
              alias,
              displayText,
              raw,
            });
          }
        }
      }
    }
    match = re.exec(text);
  }

  return matches;
}

/**
 * Normalizes a note title for case-insensitive wikilink existence checks.
 */
export function normalizeWikilinkTitle(title: string): string {
  return title.trim().toLowerCase();
}

function isNodeInsideCode(tree: Tree, pos: number): boolean {
  let node: SyntaxNode | null = tree.resolveInner(pos, 1);
  while (node) {
    if (CODE_NODE_NAMES.has(node.name)) return true;
    node = node.parent;
  }
  return false;
}

/**
 * Returns true when the given document position sits inside inline code,
 * fenced code or an indented code block.
 */
export function isPositionInCode(state: EditorState, pos: number): boolean {
  const clamped = Math.max(0, Math.min(pos, state.doc.length));
  const tree = syntaxTree(state);
  if (isNodeInsideCode(tree, clamped)) return true;
  if (clamped > 0 && isNodeInsideCode(tree, clamped - 1)) return true;
  return false;
}

/**
 * Detects an unclosed `[[query` immediately before the cursor on the same
 * line. Returns null when the cursor is not in a completable wikilink query,
 * inside code, or inside an embedded `![[...` snippet.
 */
export function findWikilinkQueryAtCursor(
  state: EditorState
): WikilinkQuery | null {
  const main = state.selection.main;
  if (!main.empty) return null;

  const head = main.head;
  if (isPositionInCode(state, head)) return null;

  const line = state.doc.lineAt(head);
  const before = state.doc.sliceString(line.from, head);
  const openIndex = before.lastIndexOf("[[");
  if (openIndex < 0) return null;
  if (openIndex > 0 && before[openIndex - 1] === "!") return null;

  const query = before.slice(openIndex + 2);
  if (
    query.includes("]]") ||
    query.includes("|") ||
    query.includes("#") ||
    query.includes("[")
  ) {
    return null;
  }

  return {
    from: line.from + openIndex,
    to: head,
    query,
  };
}

/**
 * Filters note titles for the `[[` completion popup. Matches are
 * case-insensitive, deduplicated and capped at `limit`. A trailing
 * "new note" entry is appended when the query is non-empty and does not
 * match any existing title.
 */
export function getWikilinkCompletionItems(
  query: string,
  noteTitles: readonly string[],
  limit = 6
): WikilinkCompletionItem[] {
  const trimmedQuery = query.trim();
  const needle = trimmedQuery.toLowerCase();
  const items: WikilinkCompletionItem[] = [];
  const seen = new Set<string>();

  for (const rawTitle of noteTitles) {
    const title = rawTitle.trim();
    if (!title) continue;
    const key = title.toLowerCase();
    if (seen.has(key)) continue;
    if (needle && !key.includes(needle)) continue;
    if (items.length >= limit) break;
    seen.add(key);
    items.push({ label: title, title, isNew: false });
  }

  if (
    trimmedQuery.length > 0 &&
    !noteTitles.some(
      (title) => normalizeWikilinkTitle(title) === needle
    )
  ) {
    items.push({
      label: `新建并链接「${trimmedQuery}」`,
      title: trimmedQuery,
      isNew: true,
    });
  }

  return items;
}

function rangeIntersectsSelection(
  state: EditorState,
  from: number,
  to: number
): boolean {
  for (const range of state.selection.ranges) {
    if (range.from <= to && range.to >= from) return true;
  }
  return false;
}

/**
 * Builds Live Preview decorations for Obsidian wikilinks in visible lines.
 * Skips code nodes, the frontmatter source block and links intersecting the
 * current selection (so raw Markdown syntax is revealed for editing).
 */
export function buildWikilinkDecorations(
  options: WikilinkDecorationOptions
): Range<Decoration>[] {
  const { state, visibleRanges, frontmatter } = options;
  const hasNote = options.hasNote ?? (() => true);
  const decos: Range<Decoration>[] = [];
  const tree = syntaxTree(state);
  const visitedLines = new Set<number>();

  for (const { from, to } of visibleRanges) {
    const startLine = state.doc.lineAt(from).number;
    const endLine = state.doc.lineAt(to).number;

    for (let lineNumber = startLine; lineNumber <= endLine; lineNumber += 1) {
      if (visitedLines.has(lineNumber)) continue;
      visitedLines.add(lineNumber);

      const line = state.doc.line(lineNumber);
      if (frontmatter && line.from < frontmatter.to && line.to > frontmatter.from) {
        continue;
      }

      const matches = parseWikilinksInLine(line.text, line.from);
      for (const match of matches) {
        if (
          frontmatter &&
          match.from < frontmatter.to &&
          match.to > frontmatter.from
        ) {
          continue;
        }
        if (
          isNodeInsideCode(tree, match.from) ||
          isNodeInsideCode(tree, match.to - 1)
        ) {
          continue;
        }
        if (rangeIntersectsSelection(state, match.from, match.to)) continue;

        const exists = hasNote(match.target);
        const className = exists
          ? "cm-lp-wikilink"
          : "cm-lp-wikilink cm-lp-wikilink-missing";
        const mark = Decoration.mark({
          class: className,
          attributes: { "data-wikilink": match.target },
        });

        if (match.alias) {
          const raw = match.raw;
          const pipeIndex = raw.indexOf("|");
          const afterPipe = raw.slice(pipeIndex + 1, raw.length - 2);
          const leadingSpaces =
            afterPipe.length - afterPipe.trimStart().length;
          const aliasFrom = match.from + pipeIndex + 1 + leadingSpaces;
          const aliasTo = aliasFrom + match.alias.length;

          if (aliasFrom > match.from) {
            decos.push(Decoration.replace({}).range(match.from, aliasFrom));
          }
          if (aliasTo > aliasFrom) {
            decos.push(mark.range(aliasFrom, aliasTo));
          }
          if (aliasTo < match.to) {
            decos.push(Decoration.replace({}).range(aliasTo, match.to));
          }
        } else {
          const innerFrom = match.from + 2;
          const innerTo = match.to - 2;
          decos.push(Decoration.replace({}).range(match.from, innerFrom));
          if (innerTo > innerFrom) {
            decos.push(mark.range(innerFrom, innerTo));
          }
          decos.push(Decoration.replace({}).range(innerTo, match.to));
        }
      }
    }
  }

  return decos;
}
