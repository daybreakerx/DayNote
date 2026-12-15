export type ImageSyntax = "markdown" | "wiki";

export interface ImageMatch {
  from: number;
  to: number;
  src: string;
  alt: string;
  width?: number;
  syntax: ImageSyntax;
}

const IMAGE_EXTENSION_RE = /\.(?:png|jpe?g|gif|webp|bmp|svg)$/i;

function isImageExtension(path: string): boolean {
  return IMAGE_EXTENSION_RE.test(path);
}

function parseWikiWidth(raw: string): number | undefined {
  const match = /^(\d+)(?:x\d+)?$/i.exec(raw.trim());
  if (!match) return undefined;
  const width = Number.parseInt(match[1], 10);
  return Number.isFinite(width) && width > 0 ? width : undefined;
}

interface ParsedMarkdownImage {
  end: number;
  src: string;
  alt: string;
}

/**
 * Parses a standard Markdown image (`![alt](path)`) starting at `start`
 * (where `text[start] === "!"` and `text[start + 1] === "["`).
 * Returns null for unclosed brackets/parentheses or empty destinations.
 */
function parseMarkdownImageAt(
  text: string,
  start: number
): ParsedMarkdownImage | null {
  const altStart = start + 2;
  const closeBracket = text.indexOf("]", altStart);
  if (closeBracket < 0) return null;

  const openParen = closeBracket + 1;
  if (text[openParen] !== "(") return null;

  // Scan for the matching closing parenthesis, respecting `<...>` destinations
  // and nested parentheses in relative paths.
  let depth = 1;
  let inAngle = false;
  let closeParen = -1;
  for (let i = openParen + 1; i < text.length; i += 1) {
    const ch = text[i];
    if (inAngle) {
      if (ch === ">") inAngle = false;
      continue;
    }
    if (ch === "<") {
      inAngle = true;
      continue;
    }
    if (ch === "(") {
      depth += 1;
      continue;
    }
    if (ch === ")") {
      depth -= 1;
      if (depth === 0) {
        closeParen = i;
        break;
      }
    }
  }
  if (closeParen < 0) return null;

  const content = text.slice(openParen + 1, closeParen).trim();
  if (!content) return null;

  let src: string;
  if (content.startsWith("<")) {
    const closeAngle = content.indexOf(">");
    if (closeAngle < 0) return null;
    src = content.slice(1, closeAngle).trim();
  } else {
    const whitespace = content.search(/\s/);
    src = whitespace >= 0 ? content.slice(0, whitespace) : content;
  }
  if (!src) return null;

  return {
    end: closeParen + 1,
    src,
    alt: text.slice(altStart, closeBracket).trim(),
  };
}

/**
 * Parses inline image references inside a single line of Markdown.
 *
 * Supports:
 * - Standard Markdown images: `![alt](path)`, `![alt](<path with spaces>)`
 * - Obsidian image embeds: `![[path]]`, `![[path|width]]` (only when `path`
 *   ends with a common image extension, case-insensitive)
 *
 * Cross-line syntax and unclosed constructs are ignored. Offsets are shifted
 * by `lineFrom` so they can be used directly with CodeMirror positions.
 */
export function parseImagesInLine(
  text: string,
  lineFrom: number
): ImageMatch[] {
  const matches: ImageMatch[] = [];
  let i = 0;

  while (i < text.length) {
    if (text[i] !== "!") {
      i += 1;
      continue;
    }

    // 1. Obsidian embed: ![[path]] / ![[path|width]]
    if (text.startsWith("![[", i)) {
      const close = text.indexOf("]]", i + 3);
      if (close >= 0) {
        const inner = text.slice(i + 3, close);
        const pipeIndex = inner.indexOf("|");
        const pathRaw = pipeIndex >= 0 ? inner.slice(0, pipeIndex) : inner;
        const widthRaw = pipeIndex >= 0 ? inner.slice(pipeIndex + 1) : "";
        const src = pathRaw.trim();

        if (src && isImageExtension(src)) {
          const width = pipeIndex >= 0 ? parseWikiWidth(widthRaw) : undefined;
          const match: ImageMatch = {
            from: lineFrom + i,
            to: lineFrom + close + 2,
            src,
            alt: "",
            syntax: "wiki",
          };
          if (width !== undefined) match.width = width;
          matches.push(match);
        }
        // Skip the whole embed either way so non-image embeds such as
        // `![[其他笔记]]` are never reinterpreted as Markdown images.
        i = close + 2;
        continue;
      }
      i += 1;
      continue;
    }

    // 2. Standard Markdown image: ![alt](path)
    if (text[i + 1] === "[") {
      const parsed = parseMarkdownImageAt(text, i);
      if (parsed) {
        matches.push({
          from: lineFrom + i,
          to: lineFrom + parsed.end,
          src: parsed.src,
          alt: parsed.alt,
          syntax: "markdown",
        });
        i = parsed.end;
        continue;
      }
    }

    i += 1;
  }

  return matches;
}
