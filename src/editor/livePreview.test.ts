import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { selectionIntersects, toggleTaskMarkerText } from "./livePreview";

describe("Obsidian Live Preview helpers", () => {
  it("detects when cursor intersects a syntax range", () => {
    const state = EditorState.create({
      doc: "# Title\n\n**bold** text",
      selection: EditorSelection.cursor(12),
    });

    // Heading range [0, 7] does not intersect cursor at 12
    expect(selectionIntersects(state, 0, 7)).toBe(false);
    // Bold range [9, 17] intersects cursor at 12
    expect(selectionIntersects(state, 9, 17)).toBe(true);
  });

  it("toggles markdown task markers losslessly", () => {
    expect(toggleTaskMarkerText("[ ]")).toBe("[x]");
    expect(toggleTaskMarkerText("[x]")).toBe("[ ]");
    expect(toggleTaskMarkerText("[X]")).toBe("[ ]");
  });
});
