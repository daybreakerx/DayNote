import {
  type MarkdownHeadingSection,
  parseMarkdownHeadingsFromString,
} from "@daybreakerx/markdown-editor/core";

export interface OutlineItem {
  lineNumber: number;
  level: number;
  /** Zero-based visual indent depth normalized against the minimum heading level in the document. */
  depth: number;
  text: string;
  fingerprint: string;
}

/**
 * Normalizes parsed Markdown headings so the shallowest heading level present
 * in the document starts at indent depth 0.
 */
export function normalizeOutlineItems(
  headings: readonly Pick<
    MarkdownHeadingSection,
    "lineNumber" | "level" | "text" | "fingerprint"
  >[]
): OutlineItem[] {
  if (headings.length === 0) return [];
  let minLevel = 6;
  for (const heading of headings) {
    if (heading.level < minLevel) {
      minLevel = heading.level;
    }
  }
  return headings.map((heading) => ({
    lineNumber: heading.lineNumber,
    level: heading.level,
    depth: Math.max(0, heading.level - minLevel),
    text: heading.text,
    fingerprint: heading.fingerprint,
  }));
}

/**
 * Extracts ATX headings (H1–H6) from raw Markdown (skipping frontmatter and
 * fenced code blocks) and returns normalized outline items.
 */
export function buildDocumentOutline(markdown: string): OutlineItem[] {
  return normalizeOutlineItems(parseMarkdownHeadingsFromString(markdown));
}

/**
 * Returns the index of the last heading at or above `visibleTopLine`.
 * Defaults to `0` when scrolled above the first heading, or `-1` when empty.
 */
export function findActiveOutlineIndex(
  items: readonly Pick<OutlineItem, "lineNumber">[],
  visibleTopLine: number
): number {
  if (items.length === 0) return -1;
  const line = Number.isFinite(visibleTopLine) ? visibleTopLine : 1;
  let activeIndex = 0;
  for (let i = 0; i < items.length; i += 1) {
    if (items[i].lineNumber <= line) {
      activeIndex = i;
    } else {
      break;
    }
  }
  return activeIndex;
}
