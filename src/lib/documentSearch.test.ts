import { describe, expect, it } from "vitest";
import {
  findAllMatches,
  replaceAllOccurrences,
  wrapMatchIndex,
} from "./documentSearch";

describe("documentSearch", () => {
  it("finds case-insensitive and case-sensitive matches without overlap", () => {
    const text = "DayNote daynote DAYNOTE aaaa";
    expect(findAllMatches(text, "daynote", false)).toEqual([
      { from: 0, to: 7 },
      { from: 8, to: 15 },
      { from: 16, to: 23 },
    ]);
    expect(findAllMatches(text, "DayNote", true)).toEqual([{ from: 0, to: 7 }]);
    expect(findAllMatches(text, "aa", false)).toEqual([
      { from: 24, to: 26 },
      { from: 26, to: 28 },
    ]);
    expect(findAllMatches(text, "", false)).toEqual([]);
  });

  it("wraps match indices cleanly in both directions", () => {
    expect(wrapMatchIndex(-1, 1, 3)).toBe(0);
    expect(wrapMatchIndex(-1, -1, 3)).toBe(2);
    expect(wrapMatchIndex(2, 1, 3)).toBe(0);
    expect(wrapMatchIndex(0, -1, 3)).toBe(2);
    expect(wrapMatchIndex(0, 1, 0)).toBe(-1);
  });

  it("replaces all occurrences accurately", () => {
    const res = replaceAllOccurrences("Foo bar foo BAZ", "foo", "qux", false);
    expect(res).toEqual({ nextText: "qux bar qux BAZ", count: 2 });

    const cs = replaceAllOccurrences("Foo bar foo BAZ", "foo", "qux", true);
    expect(cs).toEqual({ nextText: "Foo bar qux BAZ", count: 1 });
  });
});
