import { describe, expect, it } from "vitest";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_DOCK_STRIP_WIDTH,
  formatShortcutLabel,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MAX_DOCK_STRIP_WIDTH,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
  MIN_DOCK_STRIP_WIDTH,
  type DockHideMode,
} from "./settings";

describe("settings constants & formatShortcutLabel", () => {
  it("exports expected dock hide mode, strip width, peek, and handle length bounds", () => {
    const validModes: DockHideMode[] = ["strip", "tag"];
    expect(validModes).toContain(DEFAULT_DOCK_HIDE_MODE);
    expect(DEFAULT_DOCK_HIDE_MODE).toBe("strip");
    expect(DEFAULT_DOCK_STRIP_WIDTH).toBe(10);
    expect(MIN_DOCK_STRIP_WIDTH).toBe(2);
    expect(MAX_DOCK_STRIP_WIDTH).toBe(20);
    expect(DEFAULT_DOCK_PEEK_WIDTH).toBe(4);
    expect(MIN_DOCK_PEEK_WIDTH).toBe(2);
    expect(MAX_DOCK_PEEK_WIDTH).toBe(14);
    expect(DEFAULT_DOCK_HANDLE_LENGTH).toBe(52);
    expect(MIN_DOCK_HANDLE_LENGTH).toBe(24);
    expect(MAX_DOCK_HANDLE_LENGTH).toBe(160);
  });

  it("formats punctuation shortcut key names cleanly", () => {
    const cases: Array<[string, string]> = [
      ["CommandOrControl+Slash", "Ctrl+/"],
      ["CommandOrControl+Backslash", "Ctrl+\\"],
      ["CommandOrControl+BracketLeft", "Ctrl+["],
      ["CommandOrControl+BracketRight", "Ctrl+]"],
      ["CommandOrControl+Minus", "Ctrl+-"],
      ["CommandOrControl+Equal", "Ctrl+="],
      ["CommandOrControl+Comma", "Ctrl+,"],
      ["CommandOrControl+Period", "Ctrl+."],
      ["CommandOrControl+Semicolon", "Ctrl+;"],
      ["CommandOrControl+Quote", "Ctrl+'"],
      ["CommandOrControl+Backquote", "Ctrl+`"],
    ];
    for (const [accelerator, expected] of cases) {
      expect(formatShortcutLabel(accelerator)).toBe(expected);
    }
  });
});
