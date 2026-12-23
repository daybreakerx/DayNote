import { describe, expect, it } from "vitest";
import { en } from "./en";
import { getEditorLabels, resolveLocale, translate } from "./index";
import { zhCN, type TranslationKey } from "./zh-CN";

function extractPlaceholders(value: string): string[] {
  const matches = value.match(/\{\{[^}]+\}\}/g) ?? [];
  return [...new Set(matches)].sort();
}

describe("i18n dictionaries", () => {
  it("keeps zh-CN and en keys strictly 1:1", () => {
    const zhKeys = Object.keys(zhCN).sort();
    const enKeys = Object.keys(en).sort();
    expect(enKeys).toEqual(zhKeys);
  });

  it("preserves identical interpolation placeholders across locales", () => {
    for (const key of Object.keys(zhCN) as TranslationKey[]) {
      expect(extractPlaceholders(en[key]), `placeholder mismatch for ${key}`).toEqual(
        extractPlaceholders(zhCN[key])
      );
    }
  });

  it("interpolates variables and resolves system locale properly", () => {
    expect(translate("en", "note.hideWindowCount", { count: 3 })).toBe(
      "Hide window (3 notes)"
    );
    expect(translate("zh-CN", "note.hideWindowCount", { count: 3 })).toBe(
      "隐藏窗口（共 3 个便签）"
    );
    expect(resolveLocale("system", "en")).toBe("en");
    expect(resolveLocale("system", "zh-CN")).toBe("zh-CN");
    expect(resolveLocale("en", "zh-CN")).toBe("en");
    expect(resolveLocale("zh-CN", "en")).toBe("zh-CN");
  });

  it("provides complete localized EditorLabels", () => {
    const labels = getEditorLabels("en");
    expect(labels.placeholder).toBe("Start writing…");
    expect(labels.foldHeadingAria).toBe("Fold section");
    expect(labels.todoFabTooltip).toBe("Add / toggle task");
  });
});
