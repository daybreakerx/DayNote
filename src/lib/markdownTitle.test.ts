import { describe, expect, it } from "vitest";
import { extractNoteTitle } from "./markdownTitle";

describe("extractNoteTitle", () => {
  it("strips heading and bold markers", () => {
    expect(extractNoteTitle("**Dataset Factory开发计划**")).toBe(
      "Dataset Factory开发计划"
    );
    expect(extractNoteTitle("## **项目周报** #2")).toBe("项目周报 #2");
  });

  it("strips nested inline formatting, links, code, and strikethrough", () => {
    expect(
      extractNoteTitle(
        "- [ ] 完成 [Tauri 文档](https://tauri.app) 与 `updater` ~~旧方案~~ *测试*"
      )
    ).toBe("完成 Tauri 文档 与 updater 旧方案 测试");
  });

  it("skips blank lines and thematic breaks, falling back when empty", () => {
    expect(extractNoteTitle("\n---\n\n> __重点事项__")).toBe("重点事项");
    expect(extractNoteTitle("   \n***\n")).toBe("新便签");
  });

  it("preserves underscores inside identifiers", () => {
    expect(extractNoteTitle("check_for_updates 调试记录")).toBe(
      "check_for_updates 调试记录"
    );
  });
});
