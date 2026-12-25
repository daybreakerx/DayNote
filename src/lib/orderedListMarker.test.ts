import { markdown } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { buildOrderedListMarkerDecorations } from "./orderedListMarker";

function collectMarkedTexts(doc: string): string[] {
  const state = EditorState.create({
    doc,
    extensions: [markdown()],
  });
  const decos = buildOrderedListMarkerDecorations(state, [
    { from: 0, to: state.doc.length },
  ]);
  const result: string[] = [];
  const cursor = decos.iter();
  while (cursor.value) {
    result.push(state.sliceDoc(cursor.from, cursor.to));
    cursor.next();
  }
  return result;
}

describe("buildOrderedListMarkerDecorations", () => {
  it("marks ordered list markers including nested items and paren style", () => {
    const doc = [
      "1. First item",
      "2. Second item",
      "   1. Nested ordered",
      "10) Tenth item",
    ].join("\n");

    expect(collectMarkedTexts(doc)).toEqual(["1.", "2.", "1.", "10)"]);
  });

  it("ignores unordered list markers and inline numbers", () => {
    const doc = [
      "- Bullet item",
      "* Star item",
      "Release 1.2 is live.",
      "1. Real ordered item",
    ].join("\n");

    expect(collectMarkedTexts(doc)).toEqual(["1."]);
  });
});
