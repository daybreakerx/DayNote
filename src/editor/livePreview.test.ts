import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { parseFrontmatterBlock } from "./frontmatter";
import { parseImagesInLine } from "./images";
import {
  isSafeHttpUrl,
  parseHighlightsInLine,
  selectionIntersects,
  toggleTaskMarkerText,
} from "./livePreview";
import {
  findWikilinkQueryAtCursor,
  getWikilinkCompletionItems,
  parseWikilinksInLine,
} from "./wikilinks";

describe("livePreview helpers", () => {
  it("toggles markdown task checkbox markers cleanly", () => {
    expect(toggleTaskMarkerText("[ ]")).toBe("[x]");
    expect(toggleTaskMarkerText("[x]")).toBe("[ ]");
    expect(toggleTaskMarkerText("[X]")).toBe("[ ]");
  });

  it("detects cursor intersection for Obsidian-style syntax reveal", () => {
    const state = EditorState.create({
      doc: "Hello **world**!",
      selection: { anchor: 9 },
    });
    expect(selectionIntersects(state, 6, 15)).toBe(true);
    expect(selectionIntersects(state, 0, 5)).toBe(false);
  });

  it("validates only safe http/https URLs for external link opening", () => {
    expect(isSafeHttpUrl("https://tauri.app/v2")).toBe(true);
    expect(isSafeHttpUrl("http://localhost:1420")).toBe(true);
    expect(isSafeHttpUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeHttpUrl("file:///C:/Windows/system32/cmd.exe")).toBe(false);
    expect(isSafeHttpUrl("https://example.com/bad url")).toBe(false);
  });
});

describe("parseFrontmatterBlock", () => {
  it("parses scalar, inline list and boolean properties", () => {
    const doc = [
      "---",
      'title: "DayNote 概览"',
      "tags: [工作, 待办]",
      "done: true",
      "draft: false",
      "---",
      "",
      "正文",
    ].join("\n");

    const parsed = parseFrontmatterBlock(doc);
    expect(parsed).not.toBeNull();
    expect(parsed?.from).toBe(0);
    expect(parsed?.rawYaml).toContain('title: "DayNote 概览"');
    expect(doc.slice(parsed!.to)).toBe("\n\n正文");

    expect(parsed?.properties).toHaveLength(4);
    expect(parsed?.properties[0]).toMatchObject({
      key: "title",
      kind: "string",
      value: "DayNote 概览",
    });
    expect(parsed?.properties[1]).toMatchObject({
      key: "tags",
      kind: "list",
      items: ["工作", "待办"],
    });
    expect(parsed?.properties[2]).toMatchObject({
      key: "done",
      kind: "boolean",
      value: "true",
    });
    expect(parsed?.properties[3]).toMatchObject({
      key: "draft",
      kind: "boolean",
      value: "false",
    });
  });

  it("parses multiline lists, empty values and complex values gracefully", () => {
    const doc = [
      "---",
      "tags:",
      "  - 工作",
      "  - '待办'",
      "empty:",
      "count: 3",
      "meta:",
      "  author: DayNote",
      "  version: 1",
      "---",
      "",
    ].join("\n");

    const parsed = parseFrontmatterBlock(doc);
    expect(parsed).not.toBeNull();
    expect(parsed?.properties).toEqual([
      {
        key: "tags",
        kind: "list",
        value: "工作, 待办",
        items: ["工作", "待办"],
        rawValue: "",
      },
      {
        key: "empty",
        kind: "empty",
        value: "",
        items: [],
        rawValue: "",
      },
      {
        key: "count",
        kind: "string",
        value: "3",
        items: [],
        rawValue: "3",
      },
      {
        key: "meta",
        kind: "complex",
        value: "author: DayNote version: 1",
        items: [],
        rawValue: "author: DayNote\nversion: 1",
      },
    ]);
  });

  it("returns an empty properties list for an empty frontmatter block", () => {
    const parsed = parseFrontmatterBlock("---\n---\n");
    expect(parsed).toEqual({
      from: 0,
      to: 7,
      rawYaml: "",
      properties: [],
    });
  });

  it("ignores frontmatter that is not at the start of the document", () => {
    expect(parseFrontmatterBlock("intro\n---\ntitle: x\n---\n")).toBeNull();
    expect(parseFrontmatterBlock("---\ntitle: x\n")).toBeNull();
  });

  it("supports CRLF frontmatter blocks", () => {
    const doc = "---\r\ntitle: x\r\n---\r\nbody";
    const parsed = parseFrontmatterBlock(doc);
    expect(parsed).not.toBeNull();
    expect(parsed?.rawYaml).toBe("title: x");
    expect(parsed?.properties[0]).toMatchObject({
      key: "title",
      kind: "string",
      value: "x",
    });
    expect(doc.slice(parsed!.to)).toBe("\r\nbody");
  });
});

describe("parseWikilinksInLine", () => {
  it("parses plain, aliased and heading wikilinks", () => {
    const line = "看 [[A]] 和 [[B|别名]] 以及 [[C#标题|显示]] 与 [[D#小节]]";
    const links = parseWikilinksInLine(line, 0);

    expect(links).toHaveLength(4);
    expect(links[0]).toMatchObject({
      target: "A",
      heading: "",
      alias: "",
      displayText: "A",
      raw: "[[A]]",
    });
    expect(line.slice(links[0].from, links[0].to)).toBe("[[A]]");
    expect(links[1]).toMatchObject({
      target: "B",
      heading: "",
      alias: "别名",
      displayText: "别名",
      raw: "[[B|别名]]",
    });
    expect(links[2]).toMatchObject({
      target: "C",
      heading: "标题",
      alias: "显示",
      displayText: "显示",
      raw: "[[C#标题|显示]]",
    });
    expect(links[3]).toMatchObject({
      target: "D",
      heading: "小节",
      alias: "",
      displayText: "D › 小节",
      raw: "[[D#小节]]",
    });
  });

  it("ignores embedded images, empty links and whitespace-only links", () => {
    const line = "![[image.png]] [[]] [[   ]] [[#only-heading]] [[Real]]";
    const links = parseWikilinksInLine(line, 0);
    expect(links).toHaveLength(1);
    expect(links[0]).toMatchObject({ target: "Real", raw: "[[Real]]" });
  });

  it("trims target/alias and respects the line offset", () => {
    const links = parseWikilinksInLine("[[  Note  |  别名  ]]", 50);
    expect(links).toHaveLength(1);
    expect(links[0]).toMatchObject({
      from: 50,
      to: 50 + "[[  Note  |  别名  ]]".length,
      target: "Note",
      heading: "",
      alias: "别名",
      displayText: "别名",
    });
  });
});

describe("parseImagesInLine", () => {
  it("parses standard Markdown images with and without alt text", () => {
    const line =
      "前 ![示意图](assets/demo.png) 后 ![](https://example.com/pic.jpg)";
    const images = parseImagesInLine(line, 10);

    expect(images).toHaveLength(2);
    expect(images[0]).toMatchObject({
      from: 12,
      to: 12 + "![示意图](assets/demo.png)".length,
      src: "assets/demo.png",
      alt: "示意图",
      syntax: "markdown",
    });
    expect(line.slice(images[0].from - 10, images[0].to - 10)).toBe(
      "![示意图](assets/demo.png)"
    );
    expect(images[1]).toMatchObject({
      src: "https://example.com/pic.jpg",
      alt: "",
      syntax: "markdown",
    });
    expect(images[1].width).toBeUndefined();
  });

  it("supports angle-bracket destinations and ignores unclosed syntax", () => {
    const line =
      "![带空格](<assets/my image.png>) ![未闭合](assets/x.png";
    const images = parseImagesInLine(line, 0);

    expect(images).toHaveLength(1);
    expect(images[0]).toMatchObject({
      from: 0,
      to: "![带空格](<assets/my image.png>)".length,
      src: "assets/my image.png",
      alt: "带空格",
      syntax: "markdown",
    });
    expect(parseImagesInLine("![alt](assets/a.png", 0)).toEqual([]);
    expect(parseImagesInLine("![alt]()", 0)).toEqual([]);
  });

  it("parses Obsidian image embeds with optional width", () => {
    const line =
      "![[foo.png]] 与 ![[图 片.jpg|300]] 和 ![[diagram.SVG|420x200]]";
    const images = parseImagesInLine(line, 100);

    expect(images).toHaveLength(3);
    expect(images[0]).toMatchObject({
      from: 100,
      to: 100 + "![[foo.png]]".length,
      src: "foo.png",
      alt: "",
      syntax: "wiki",
    });
    expect(images[0].width).toBeUndefined();
    expect(images[1]).toMatchObject({
      src: "图 片.jpg",
      width: 300,
      syntax: "wiki",
    });
    expect(images[2]).toMatchObject({
      src: "diagram.SVG",
      width: 420,
      syntax: "wiki",
    });
  });

  it("ignores non-image embeds such as note wikilinks", () => {
    expect(
      parseImagesInLine("![[其他笔记]] ![[archive.zip]] ![[Real]]", 0)
    ).toEqual([]);

    const line = "![[其他笔记]] 和 ![[photo.webp]]";
    const images = parseImagesInLine(line, 0);
    expect(images).toHaveLength(1);
    expect(line.slice(images[0].from, images[0].to)).toBe("![[photo.webp]]");
    expect(images[0]).toMatchObject({ src: "photo.webp", syntax: "wiki" });
  });
});

describe("wikilink completion helpers", () => {
  it("filters note titles case-insensitively and appends a create item", () => {
    const items = getWikilinkCompletionItems("日", [
      "日报",
      "日程",
      "周报",
      "日报",
    ]);
    expect(items.map((item) => item.title)).toEqual(["日报", "日程", "日"]);
    expect(items[0].isNew).toBe(false);
    expect(items[2]).toMatchObject({
      label: "新建并链接「日」",
      isNew: true,
    });
  });

  it("does not append a create item when the query already exists", () => {
    const items = getWikilinkCompletionItems("日报", ["日报", "日程"]);
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ title: "日报", isNew: false });
  });

  it("caps existing title matches at six entries", () => {
    const titles = Array.from({ length: 8 }, (_, index) => `便签${index + 1}`);
    const items = getWikilinkCompletionItems("", titles);
    expect(items).toHaveLength(6);
    expect(items.every((item) => !item.isNew)).toBe(true);
  });

  it("detects unclosed [[query at the cursor and ignores code or embeds", () => {
    const extension = markdown({ base: markdownLanguage });

    const openState = EditorState.create({
      doc: "写 [[日报",
      selection: { anchor: "写 [[日报".length },
      extensions: [extension],
    });
    expect(findWikilinkQueryAtCursor(openState)).toEqual({
      from: 2,
      to: "写 [[日报".length,
      query: "日报",
    });

    const embedState = EditorState.create({
      doc: "![[日报",
      selection: { anchor: "![[日报".length },
      extensions: [extension],
    });
    expect(findWikilinkQueryAtCursor(embedState)).toBeNull();

    const closedState = EditorState.create({
      doc: "[[日报]]",
      selection: { anchor: "[[日报]]".length },
      extensions: [extension],
    });
    expect(findWikilinkQueryAtCursor(closedState)).toBeNull();

    const codeState = EditorState.create({
      doc: "`[[日报`",
      selection: { anchor: 5 },
      extensions: [extension],
    });
    expect(findWikilinkQueryAtCursor(codeState)).toBeNull();
  });
});

describe("parseHighlightsInLine", () => {
  it("parses single and multiple ==highlight== spans and skips invalid sequences", () => {
    const line = "pre ==重点A== mid ==重点B== ===not=== ==== \\==escaped==";
    const matches = parseHighlightsInLine(line, 10);
    expect(matches).toHaveLength(2);
    expect(line.slice(matches[0].contentFrom - 10, matches[0].contentTo - 10)).toBe(
      "重点A"
    );
    expect(line.slice(matches[1].contentFrom - 10, matches[1].contentTo - 10)).toBe(
      "重点B"
    );
  });

  it("does not mis-parse === inside a ==highlight== span", () => {
    const line = "check ==a === b== done";
    const spans = parseHighlightsInLine(line, 0);
    expect(spans).toHaveLength(1);
    expect(line.slice(spans[0].contentFrom, spans[0].contentTo)).toBe("a === b");
  });

  it("ignores trailing triple equals when looking for closing highlight delimiter", () => {
    expect(parseHighlightsInLine("==a===", 0)).toEqual([]);
  });
});
