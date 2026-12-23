import { setLocale } from "./i18n";
setLocale("zh-CN");
import { describe, expect, it } from "vitest";
import { keyboardEventToAccelerator } from "./shortcutRecorder";

interface EventInit {
  code: string;
  key?: string;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  metaKey?: boolean;
}

function makeKeyboardEvent(init: EventInit): KeyboardEvent {
  return {
    key: init.key ?? "",
    code: init.code,
    ctrlKey: init.ctrlKey ?? false,
    altKey: init.altKey ?? false,
    shiftKey: init.shiftKey ?? false,
    metaKey: init.metaKey ?? false,
  } as unknown as KeyboardEvent;
}

describe("keyboardEventToAccelerator", () => {
  it("returns null for standalone modifier keys", () => {
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ key: "Control", code: "ControlLeft" }))
    ).toBeNull();
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({ key: "Control", code: "ControlLeft", ctrlKey: true })
      )
    ).toBeNull();
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ key: "Alt", code: "AltLeft", altKey: true }))
    ).toBeNull();
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ key: "Shift", code: "ShiftLeft", shiftKey: true }))
    ).toBeNull();
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ key: "Meta", code: "MetaLeft", metaKey: true }))
    ).toBeNull();
  });

  it("maps Ctrl and Meta to CommandOrControl", () => {
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({ key: "n", code: "KeyN", ctrlKey: true })
      )
    ).toEqual({ accelerator: "CommandOrControl+N" });
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({ key: "k", code: "KeyK", metaKey: true })
      )
    ).toEqual({ accelerator: "CommandOrControl+K" });
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({
          key: "k",
          code: "KeyK",
          ctrlKey: true,
          metaKey: true,
        })
      )
    ).toEqual({ accelerator: "CommandOrControl+K" });
  });

  it("orders modifiers as CommandOrControl, Alt, Shift regardless of press order", () => {
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({
          key: "z",
          code: "KeyZ",
          ctrlKey: true,
          altKey: true,
          shiftKey: true,
        })
      )
    ).toEqual({ accelerator: "CommandOrControl+Alt+Shift+Z" });
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({
          key: "z",
          code: "KeyZ",
          shiftKey: true,
          altKey: true,
          metaKey: true,
        })
      )
    ).toEqual({ accelerator: "CommandOrControl+Alt+Shift+Z" });
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({
          key: "a",
          code: "KeyA",
          altKey: true,
          shiftKey: true,
        })
      )
    ).toEqual({ accelerator: "Alt+Shift+A" });
  });

  it("maps letter and digit codes", () => {
    for (let i = 0; i < 26; i += 1) {
      const letter = String.fromCharCode(65 + i);
      expect(
        keyboardEventToAccelerator(
          makeKeyboardEvent({ code: `Key${letter}`, ctrlKey: true })
        )
      ).toEqual({ accelerator: `CommandOrControl+${letter}` });
    }
    for (let i = 0; i <= 9; i += 1) {
      expect(
        keyboardEventToAccelerator(
          makeKeyboardEvent({ code: `Digit${i}`, ctrlKey: true })
        )
      ).toEqual({ accelerator: `CommandOrControl+${i}` });
    }
  });

  it("maps F1..F12 and allows function keys without modifiers", () => {
    for (let i = 1; i <= 12; i += 1) {
      expect(
        keyboardEventToAccelerator(makeKeyboardEvent({ code: `F${i}` }))
      ).toEqual({ accelerator: `F${i}` });
      expect(
        keyboardEventToAccelerator(
          makeKeyboardEvent({ code: `F${i}`, altKey: true })
        )
      ).toEqual({ accelerator: `Alt+F${i}` });
    }
  });

  it("requires a modifier for non-function keys", () => {
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ key: "a", code: "KeyA" }))
    ).toEqual({ error: "请包含 Ctrl、Alt 或 Shift 组合键" });
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ code: "Space" }))
    ).toEqual({ error: "请包含 Ctrl、Alt 或 Shift 组合键" });
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ code: "Digit5" }))
    ).toEqual({ error: "请包含 Ctrl、Alt 或 Shift 组合键" });
  });

  it("maps special named keys to Tauri global-shortcut names", () => {
    const cases: Array<[string, string]> = [
      ["Space", "Space"],
      ["Tab", "Tab"],
      ["Enter", "Enter"],
      ["Backspace", "Backspace"],
      ["Delete", "Delete"],
      ["Insert", "Insert"],
      ["Home", "Home"],
      ["End", "End"],
      ["PageUp", "PageUp"],
      ["PageDown", "PageDown"],
      ["ArrowUp", "Up"],
      ["ArrowDown", "Down"],
      ["ArrowLeft", "Left"],
      ["ArrowRight", "Right"],
      ["Minus", "Minus"],
      ["Equal", "Equal"],
      ["BracketLeft", "BracketLeft"],
      ["BracketRight", "BracketRight"],
      ["Backslash", "Backslash"],
      ["Semicolon", "Semicolon"],
      ["Quote", "Quote"],
      ["Comma", "Comma"],
      ["Period", "Period"],
      ["Slash", "Slash"],
      ["Backquote", "Backquote"],
    ];

    for (const [code, expectedKey] of cases) {
      expect(
        keyboardEventToAccelerator(
          makeKeyboardEvent({ code, ctrlKey: true, altKey: true })
        )
      ).toEqual({ accelerator: `CommandOrControl+Alt+${expectedKey}` });
    }
  });

  it("returns an unsupported-key error for unmapped codes", () => {
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({ code: "CapsLock", ctrlKey: true })
      )
    ).toEqual({
      error: "暂不支持该按键，请尝试字母、数字或功能键",
    });
    expect(
      keyboardEventToAccelerator(
        makeKeyboardEvent({ code: "IntlRo", ctrlKey: true })
      )
    ).toEqual({
      error: "暂不支持该按键，请尝试字母、数字或功能键",
    });
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ code: "NumpadEnter" }))
    ).toEqual({
      error: "暂不支持该按键，请尝试字母、数字或功能键",
    });
    expect(
      keyboardEventToAccelerator(makeKeyboardEvent({ code: "F13" }))
    ).toEqual({
      error: "暂不支持该按键，请尝试字母、数字或功能键",
    });
  });
});
