import { describe, expect, it } from "vitest";
import { formatPreviewLines } from "./TrayPreviewWindow";

describe("formatPreviewLines", () => {
  it("strips heading hashes and inline formatting", () => {
    expect(
      formatPreviewLines(
        "# **项目周报**\n## 进展\n###### 子项 `code` ==高亮== ~~旧版~~ *斜体*"
      )
    ).toEqual([
      "项目周报",
      "进展",
      "子项 code 高亮 旧版 斜体",
    ]);
  });

  it("converts markdown task lists to checkbox glyphs", () => {
    expect(
      formatPreviewLines(
        "- [ ] 未完成任务\n* [ ] 另一个待办\n- [x] 已完成小写\n- [X] 已完成大写"
      )
    ).toEqual([
      "☐ 未完成任务",
      "☐ 另一个待办",
      "☑ 已完成小写",
      "☑ 已完成大写",
    ]);
  });

  it("formats links, wikilinks, and quotes cleanly", () => {
    expect(
      formatPreviewLines(
        "> 引用 [[目标便签]] 与 [[原名|别名]]\n查看 [文档](https://example.com) 说明"
      )
    ).toEqual([
      "│ 引用 目标便签 与 别名",
      "查看 文档 说明",
    ]);
  });

  it("skips blank lines and returns empty array for whitespace", () => {
    expect(formatPreviewLines("   \n\n  ")).toEqual([]);
    expect(formatPreviewLines("# 标题\n\n正文")).toEqual(["标题", "正文"]);
  });
});
