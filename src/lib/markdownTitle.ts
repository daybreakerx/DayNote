/**
 * Extracts a clean plain-text title from a Markdown note for the collapsed header bar.
 * Strips block-level prefixes (headings, blockquotes, lists, task checkboxes) and
 * inline Markdown formatting (bold, italic, strikethrough, inline code, links, images).
 */
export function stripMarkdownSyntax(line: string): string {
  let text = line.trim();
  if (!text) return "";

  // Skip thematic breaks (---, ***, ___)
  if (/^(?:[-*_]\s*){3,}$/.test(text)) return "";

  // Strip nested block-level prefixes (blockquote, heading, list, task checkbox)
  let prev = "";
  while (text !== prev) {
    prev = text;
    text = text
      .replace(/^>\s*/, "")
      .replace(/^#{1,6}(?:\s+|$)/, "")
      .replace(/^(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?/, "")
      .trim();
  }

  // Strip trailing closing ATX hashes
  text = text.replace(/\s+#+\s*$/, "");

  // Inline images and links: ![alt](url) -> alt, [label](url) -> label
  text = text
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");

  // Inline code spans: ``code`` or `code` -> code
  text = text.replace(/(`+)([^`]+?)\1/g, "$2");

  // Emphasis & strikethrough (loop to handle nesting like ***bold italic*** or ~~**text**~~)
  prev = "";
  while (text !== prev) {
    prev = text;
    text = text
      .replace(/(\*\*\*|___)(.+?)\1/g, "$2")
      .replace(/(\*\*|__)(.+?)\1/g, "$2")
      .replace(/~~(.+?)~~/g, "$1")
      .replace(/(^|[^\w\\])\*([^*\n]+?)\*(?!\*)/g, "$1$2")
      .replace(/(^|[^\w\\])_([^_\n]+?)_(?!_)/g, "$1$2");
  }

  // Unescape common Markdown backslash escapes
  text = text.replace(/\\([\\`*_{}[\]()#+\-.!~>])/g, "$1");

  return text.replace(/\s+/g, " ").trim();
}

export function extractNoteTitle(content: string, fallback = "新便签"): string {
  for (const rawLine of content.split(/\r?\n/)) {
    const cleaned = stripMarkdownSyntax(rawLine);
    if (cleaned) return cleaned;
  }
  return fallback;
}
