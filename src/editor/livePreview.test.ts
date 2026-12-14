import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import {
  isSafeHttpUrl,
  selectionIntersects,
  toggleTaskMarkerText,
} from "./livePreview";

describe("livePreview helpers", () => {
  it("toggles markdown task checkbox markers cleanly", () => {
    expect(toggleTaskMarkerText("[ ]")).toBe("[x]");
    expect(toggleTaskMarkerText("[x]")).toBe("[ ]");
    expect(toggleTaskMarkerText("[X]")).toBe("[ ]");
  });

  it("detects cursor intersection for Obsidian-style syntax reveal", () => {
    const state = EditorState.create({
      doc: "Hello **world**!",
      selection: { anchor: 9 },
    });
    expect(selectionIntersects(state, 6, 15)).toBe(true);
    expect(selectionIntersects(state, 0, 5)).toBe(false);
  });

  it("validates only safe http/https URLs for external link opening", () => {
    expect(isSafeHttpUrl("https://tauri.app/v2")).toBe(true);
    expect(isSafeHttpUrl("http://localhost:1420")).toBe(true);
    expect(isSafeHttpUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeHttpUrl("file:///C:/Windows/system32/cmd.exe")).toBe(false);
    expect(isSafeHttpUrl("https://example.com/bad url")).toBe(false);
  });
});
