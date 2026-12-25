import { buildInsertMarkdownTransaction } from "@daybreakerx/markdown-editor/core";
import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { DEFAULT_SHORTCUTS } from "../types/settings";
import {
  buildShortcutGroups,
  getSyntaxCategories,
  matchesShortcutQuery,
  matchesSyntaxQuery,
  SHORTCUT_GROUPS,
  SYNTAX_CATEGORIES,
} from "./cheatsheetData";
import { toSharedInsertPayload } from "./insertMarkdownPayload";

describe("cheatsheetData", () => {
  it("defines expected syntax categories and valid insert payloads", () => {
    expect(SYNTAX_CATEGORIES.map((c) => c.category)).toEqual([
      "文本样式",
      "标题与折叠",
      "列表与待办",
      "引用与分隔",
      "链接、图片与属性",
    ]);

    for (const cat of SYNTAX_CATEGORIES) {
      for (const item of cat.items) {
        if (item.static) {
          expect(item.insert).toBeUndefined();
          expect(item.staticDescription).toBeTruthy();
        } else {
          expect(item.insert).toBeDefined();
          const state = EditorState.create({
            doc: "",
            selection: EditorSelection.cursor(0),
          });
          const tr = state.update(
            buildInsertMarkdownTransaction(
              state,
              toSharedInsertPayload(item.insert!)
            )
          );
          expect(tr.state.doc.toString().length).toBeGreaterThan(0);
        }
      }
    }
  });

  it("matches syntax queries across Chinese keywords, aliases, and Markdown symbols", () => {
    const highlight = SYNTAX_CATEGORIES[0].items.find(
      (i) => i.id === "highlight"
    )!;
    const wikilink = SYNTAX_CATEGORIES[4].items.find(
      (i) => i.id === "wikilink"
    )!;

    expect(matchesSyntaxQuery(highlight, "文本样式", "==")).toBe(true);
    expect(matchesSyntaxQuery(highlight, "文本样式", "荧光笔")).toBe(true);
    expect(matchesSyntaxQuery(wikilink, "链接、图片与属性", "[[")).toBe(true);
    expect(matchesSyntaxQuery(wikilink, "链接、图片与属性", "双链")).toBe(true);
    expect(matchesSyntaxQuery(wikilink, "链接、图片与属性", "不存在")).toBe(false);
  });

  it("builds dynamic shortcut groups from settings", () => {
    expect(SHORTCUT_GROUPS.map((g) => g.category)).toEqual([
      "全局",
      "编辑",
      "便签窗口",
      "标签页",
    ]);

    const groups = buildShortcutGroups({
      ...DEFAULT_SHORTCUTS,
      newNote: "CommandOrControl+Shift+N",
      hideAll: null,
      cheatSheet: "CommandOrControl+Alt+Slash",
    });

    const globalItems = groups[0].items;
    expect(globalItems[0].keys).toMatch(/^(Ctrl|Cmd)\+Shift\+N$/);
    expect(globalItems[2].keys).toBeNull();
    expect(globalItems[3].keys).toMatch(/^(Ctrl|Cmd)\+Alt\+\/$/);

    expect(
      matchesShortcutQuery(globalItems[3], "全局", "速查")
    ).toBe(true);

    const tabItems = groups[3].items;
    expect(tabItems.map((item) => item.id)).toEqual([
      "tab-new",
      "tab-close",
      "tab-cycle",
      "tab-jump",
      "tab-drag",
    ]);
    expect(tabItems[0].keys).toMatch(/^(Ctrl|Cmd)\+T$/);
    expect(tabItems[1].keys).toMatch(/^(Ctrl|Cmd)\+W$/);
    expect(tabItems[2].keys).toBe("Ctrl+Tab · Ctrl+Shift+Tab");
    expect(tabItems[3].keys).toMatch(/^(Ctrl|Cmd)\+1…9$/);
    expect(tabItems[4].isGesture).toBe(true);
  });

  it("provides complete English syntax categories and shortcut groups without CJK text", () => {
    const cjkPattern = /[\u4e00-\u9fff]/;
    const enCategories = getSyntaxCategories("en");
    expect(enCategories.map((c) => c.category)).toEqual([
      "Text Formatting",
      "Headings & Folding",
      "Lists & Tasks",
      "Quotes & Dividers",
      "Links, Images & Properties",
    ]);

    for (const cat of enCategories) {
      expect(cjkPattern.test(cat.category)).toBe(false);
      for (const item of cat.items) {
        expect(cjkPattern.test(item.label)).toBe(false);
        expect(cjkPattern.test(item.src)).toBe(false);
        if (item.staticDescription) {
          expect(cjkPattern.test(item.staticDescription)).toBe(false);
        }
        if (item.insert?.placeholder) {
          expect(cjkPattern.test(item.insert.placeholder)).toBe(false);
        }
      }
    }

    const highlight = enCategories[0].items.find((i) => i.id === "highlight")!;
    expect(matchesSyntaxQuery(highlight, "Text Formatting", "highlight")).toBe(true);

    const enGroups = buildShortcutGroups(DEFAULT_SHORTCUTS, "en");
    expect(enGroups.map((g) => g.category)).toEqual([
      "Global",
      "Editing",
      "Note Window",
      "Tabs",
    ]);
    for (const group of enGroups) {
      expect(cjkPattern.test(group.category)).toBe(false);
      for (const entry of group.items) {
        expect(cjkPattern.test(entry.label)).toBe(false);
        if (entry.keys) {
          expect(cjkPattern.test(entry.keys)).toBe(false);
        }
      }
    }
    expect(matchesShortcutQuery(enGroups[0].items[0], "Global", "new note")).toBe(true);
  });
});
