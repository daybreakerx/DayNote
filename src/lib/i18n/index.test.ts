import { describe, expect, it } from "vitest";
import { NOTE_COLORS, NOTE_THEMES } from "../../types/note";
import { en } from "./en";
import { getEditorLabels, getNoteColorLabel, resolveLocale, translate } from "./index";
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
    expect(labels.copyCode).toBe("Copy code");
    expect(labels.copiedCode).toBe("Copied");
    expect(labels.mermaidLoading).toBe("Rendering diagram…");
    expect(labels.mermaidError).toBe("Mermaid render failed");
    expect(labels.mermaidEditHint).toBe("Click to edit");
    expect(labels.tableEditHint).toBe("Click to edit table");
    expect(labels.mathError).toBe("Math render failed");
    expect(labels.calloutToggleAria).toBe("Toggle callout");
    expect(labels.footnotesTitle).toBe("Footnotes");
    expect(labels.footnoteBackAria).toBe("Back to reference");

    const zhLabels = getEditorLabels("zh-CN");
    expect(zhLabels.copyCode).toBe("复制代码");
    expect(zhLabels.tableEditHint).toBe("点击编辑表格");
    expect(zhLabels.footnotesTitle).toBe("脚注");
    expect(zhLabels.footnoteBackAria).toBe("返回引用位置");

    expect(zhCN["account.notice.trialDesc"]).not.toContain("早鸟");
    expect(en["account.notice.trialDesc"].toLowerCase()).not.toContain("early bird");
  });

  it("localizes all note color labels and uses English canonical labels in NOTE_THEMES", () => {
    const cjkPattern = /[\u4e00-\u9fff]/;
    for (const color of NOTE_COLORS) {
      const enLabel = getNoteColorLabel(color, "en");
      const zhLabel = getNoteColorLabel(color, "zh-CN");
      expect(enLabel.length).toBeGreaterThan(0);
      expect(cjkPattern.test(enLabel)).toBe(false);
      expect(zhLabel.length).toBeGreaterThan(0);
      expect(NOTE_THEMES[color].label).toBe(enLabel);
    }
  });
});
