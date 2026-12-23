import { translate, getLocale, type ResolvedLocale } from "./i18n";

const MODIFIER_KEY_NAMES = new Set(["Control", "Alt", "Shift", "Meta"]);

const SPECIAL_CODE_MAP: Record<string, string> = {
  Space: "Space",
  Tab: "Tab",
  Enter: "Enter",
  Backspace: "Backspace",
  Delete: "Delete",
  Insert: "Insert",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  Backquote: "Backquote",
};

function mapCodeToKeyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  return SPECIAL_CODE_MAP[code] ?? null;
}

export function keyboardEventToAccelerator(
  event: KeyboardEvent,
  locale: ResolvedLocale = getLocale()
): { accelerator: string } | { error: string } | null {
  // Ignore standalone modifier presses and wait for the main key.
  if (MODIFIER_KEY_NAMES.has(event.key)) return null;

  const keyName = mapCodeToKeyName(event.code);
  if (!keyName) {
    return { error: translate(locale, "shortcut.unsupportedKey") };
  }

  const hasModifier = Boolean(
    event.ctrlKey || event.metaKey || event.altKey || event.shiftKey
  );
  const isFunctionKey = /^F([1-9]|1[0-2])$/.test(keyName);
  if (!hasModifier && !isFunctionKey) {
    return { error: translate(locale, "shortcut.modifierRequired") };
  }

  const modifiers: string[] = [];
  if (event.ctrlKey || event.metaKey) modifiers.push("CommandOrControl");
  if (event.altKey) modifiers.push("Alt");
  if (event.shiftKey) modifiers.push("Shift");
  modifiers.push(keyName);

  return { accelerator: modifiers.join("+") };
}
