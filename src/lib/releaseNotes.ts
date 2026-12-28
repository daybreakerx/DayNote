import type { ResolvedLocale } from "./i18n";

const ZH_HEADING_RE = /^#{1,3}\s*(?:简体中文|繁体中文|繁體中文|中文)\s*$/m;
const EN_HEADING_RE = /^#{1,3}\s*English\s*$/im;

function countCjkChars(text: string): number {
  const matches = text.match(/[\u3400-\u9fff\uf900-\ufaff]/g);
  return matches ? matches.length : 0;
}

function countLatinLetters(text: string): number {
  const matches = text.match(/[A-Za-z]/g);
  return matches ? matches.length : 0;
}

/**
 * Cleans GitHub Release Markdown into readable in-app updater notes:
 * - Drops top anchor language switcher blockquotes (`> [简体中文](#...) | [English](#...)`)
 * - Drops trailing "安装与升级方式" / "Install & Upgrade" sections irrelevant to in-app updates
 * - Strips redundant Markdown markers while preserving headings and clean bullet lists
 */
export function cleanReleaseNotesForUpdater(raw: string): string {
  let text = raw.replace(/\r\n?/g, "\n").trim();
  if (!text) return "";

  // Drop top language-switcher blockquote
  text = text.replace(
    /^>\s*\[[^\]]+\]\(#[^)]+\)(?:\s*\|\s*\[[^\]]+\]\(#[^)]+\))*\s*\n*/i,
    ""
  );

  // Drop trailing install/upgrade command sections (winget/scoop/exe instructions)
  text = text.replace(
    /\n#{1,3}\s*(?:安装与升级方式|安装方式|下载与安装|Install\s*&\s*Upgrade|Installation|Download\s*&\s*Install)(?:\s|$)[\s\S]*$/i,
    ""
  );

  // Remove HTML comments and standalone horizontal rules
  text = text.replace(/<!--[\s\S]*?-->/g, "");
  text = text.replace(/^\s*(?:---+|\*\*\*+|___+)\s*$/gm, "");

  // Convert fenced code blocks to plain lines
  text = text.replace(/```[^\n]*\n([\s\S]*?)```/g, "$1");

  // Unwrap markdown images/links
  text = text.replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1");
  text = text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1");

  const lines = text.split("\n").map((rawLine) => {
    let line = rawLine.trimEnd();
    line = line.replace(/^#{1,6}\s+/, "");
    line = line.replace(/^>\s?/, "");
    line = line.replace(/^(\s*)[-*+]\s+/, "$1• ");
    line = line.replace(/\*\*([^*\n]+)\*\*/g, "$1");
    line = line.replace(/__([^_\n]+)__/g, "$1");
    line = line.replace(/\*([^*\n]+)\*/g, "$1");
    line = line.replace(/~~([^~\n]+)~~/g, "$1");
    line = line.replace(/`([^`\n]+)`/g, "$1");
    return line.trimEnd();
  });

  return lines
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function splitByBilingualHeadings(
  normalized: string
): { zh: string; en: string } | null {
  const zhMatch = ZH_HEADING_RE.exec(normalized);
  const enMatch = EN_HEADING_RE.exec(normalized);
  if (!zhMatch || !enMatch) return null;

  const zhStart = zhMatch.index + zhMatch[0].length;
  const enStart = enMatch.index + enMatch[0].length;

  if (zhMatch.index < enMatch.index) {
    return {
      zh: normalized.slice(zhStart, enMatch.index),
      en: normalized.slice(enStart),
    };
  }
  return {
    en: normalized.slice(enStart, zhMatch.index),
    zh: normalized.slice(zhStart),
  };
}

function splitByHorizontalRuleHeuristic(
  normalized: string
): { zh: string; en: string } | null {
  const sections = normalized
    .split(/\n\s*(?:---+|\*\*\*+|___+)\s*\n/)
    .map((s) => s.trim())
    .filter(Boolean);

  if (sections.length !== 2) return null;

  const [first, second] = sections;
  const firstCjk = countCjkChars(first);
  const secondCjk = countCjkChars(second);
  const firstLatin = countLatinLetters(first);
  const secondLatin = countLatinLetters(second);

  // One section clearly Chinese-dominant, the other clearly English-dominant
  const firstIsZh = firstCjk >= 8 && firstCjk * 2 >= firstLatin;
  const secondIsEn = secondCjk <= 3 && secondLatin >= 24;
  if (firstIsZh && secondIsEn) {
    return { zh: first, en: second };
  }

  const firstIsEn = firstCjk <= 3 && firstLatin >= 24;
  const secondIsZh = secondCjk >= 8 && secondCjk * 2 >= secondLatin;
  if (firstIsEn && secondIsZh) {
    return { zh: second, en: first };
  }

  return null;
}

/**
 * Extracts the locale-matching section from a bilingual GitHub Release body
 * (compatible with `# 简体中文` / `# English` headings as well as `---`-separated
 * bilingual notes). Falls back cleanly to the full cleaned body for monolingual notes.
 */
export function selectLocalizedReleaseNotes(
  rawBody: string | null | undefined,
  locale: ResolvedLocale
): string {
  if (typeof rawBody !== "string" || !rawBody.trim()) {
    return "";
  }

  const normalized = rawBody.replace(/\r\n?/g, "\n").trim();
  const split =
    splitByBilingualHeadings(normalized) ??
    splitByHorizontalRuleHeuristic(normalized);

  if (split) {
    const primary = locale === "zh-CN" ? split.zh : split.en;
    const secondary = locale === "zh-CN" ? split.en : split.zh;
    const cleanedPrimary = cleanReleaseNotesForUpdater(primary);
    if (cleanedPrimary) return cleanedPrimary;
    return cleanReleaseNotesForUpdater(secondary);
  }

  return cleanReleaseNotesForUpdater(normalized);
}
