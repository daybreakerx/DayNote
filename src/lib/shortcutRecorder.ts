const MODIFIER_KEY_NAMES = new Set(["Control", "Alt", "Shift", "Meta"]);

const MODIFIER_REQUIRED_ERROR = "请包含 Ctrl、Alt 或 Shift 组合键";
const UNSUPPORTED_KEY_ERROR =
  "暂不支持该按键，请尝试字母、数字或功能键";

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
  event: KeyboardEvent
): { accelerator: string } | { error: string } | null {
  // Ignore standalone modifier presses and wait for the main key.
  if (MODIFIER_KEY_NAMES.has(event.key)) return null;

  const keyName = mapCodeToKeyName(event.code);
  if (!keyName) {
    return { error: UNSUPPORTED_KEY_ERROR };
  }

  const hasModifier = Boolean(
    event.ctrlKey || event.metaKey || event.altKey || event.shiftKey
  );
  const isFunctionKey = /^F([1-9]|1[0-2])$/.test(keyName);
  if (!hasModifier && !isFunctionKey) {
    return { error: MODIFIER_REQUIRED_ERROR };
  }

  const modifiers: string[] = [];
  if (event.ctrlKey || event.metaKey) modifiers.push("CommandOrControl");
  if (event.altKey) modifiers.push("Alt");
  if (event.shiftKey) modifiers.push("Shift");
  modifiers.push(keyName);

  return { accelerator: modifiers.join("+") };
}
