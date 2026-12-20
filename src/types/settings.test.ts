import { describe, expect, it } from "vitest";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_PEEK_WIDTH,
  formatShortcutLabel,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
} from "./settings";

describe("settings constants & formatShortcutLabel", () => {
  it("exports expected dock peek and handle length bounds", () => {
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
