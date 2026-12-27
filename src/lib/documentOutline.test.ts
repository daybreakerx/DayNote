import { describe, expect, it } from "vitest";
import {
  buildDocumentOutline,
  findActiveOutlineIndex,
  normalizeOutlineItems,
} from "./documentOutline";

describe("documentOutline", () => {
  it("normalizes indent depth relative to the minimum heading level", () => {
    const items = normalizeOutlineItems([
      { lineNumber: 1, level: 2, text: "Section", fingerprint: "2:Section#1" },
      { lineNumber: 5, level: 3, text: "Sub", fingerprint: "3:Sub#1" },
      { lineNumber: 10, level: 5, text: "Deep", fingerprint: "5:Deep#1" },
      { lineNumber: 14, level: 2, text: "Next", fingerprint: "2:Next#1" },
    ]);

    expect(items.map((item) => item.depth)).toEqual([0, 1, 3, 0]);
    expect(items.map((item) => item.level)).toEqual([2, 3, 5, 2]);
  });

  it("extracts headings while skipping YAML frontmatter and fenced code blocks", () => {
    const markdown = [
      "---",
      "title: Demo",
      "---",
      "",
      "## Overview",
      "```md",
      "# Not a heading inside code fence",
      "```",
      "### Details",
      "#### Edge Case",
    ].join("\n");

    const items = buildDocumentOutline(markdown);
    expect(items).toEqual([
      {
        lineNumber: 5,
        level: 2,
        depth: 0,
        text: "Overview",
        fingerprint: "2:Overview#0",
      },
      {
        lineNumber: 9,
        level: 3,
        depth: 1,
        text: "Details",
        fingerprint: "3:Details#0",
      },
      {
        lineNumber: 10,
        level: 4,
        depth: 2,
        text: "Edge Case",
        fingerprint: "4:Edge Case#0",
      },
    ]);
  });

  it("returns empty array when document has no headings", () => {
    expect(buildDocumentOutline("Just plain text\n\n- bullet")).toEqual([]);
  });

  it("finds active heading index for a given visibleTopLine", () => {
    const items = [
      { lineNumber: 4 },
      { lineNumber: 12 },
      { lineNumber: 28 },
    ];

    expect(findActiveOutlineIndex([], 5)).toBe(-1);
    expect(findActiveOutlineIndex(items, 1)).toBe(0);
    expect(findActiveOutlineIndex(items, 3)).toBe(0);
    expect(findActiveOutlineIndex(items, 4)).toBe(0);
    expect(findActiveOutlineIndex(items, 11)).toBe(0);
    expect(findActiveOutlineIndex(items, 12)).toBe(1);
    expect(findActiveOutlineIndex(items, 27)).toBe(1);
    expect(findActiveOutlineIndex(items, 28)).toBe(2);
    expect(findActiveOutlineIndex(items, 100)).toBe(2);
    expect(findActiveOutlineIndex(items, Number.NaN)).toBe(0);
  });
});
