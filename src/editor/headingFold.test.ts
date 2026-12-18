import { EditorState, Text } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import {
  applyFoldedHeadingFingerprints,
  collectFoldedHeadingFingerprints,
  createHeadingFoldExtension,
  parseMarkdownHeadings,
} from "./headingFold";

describe("headingFold", () => {
  it("parses heading hierarchy, disambiguates duplicates, and skips frontmatter and code fences", () => {
    const docText = [
      "---",
      "title: Test",
      "---",
      "# Project",
      "intro line",
      "## Todo",
      "- item 1",
      "```bash",
      "# comment inside code block",
      "```",
      "## Todo",
      "- item 2",
      "# EmptyNext",
      "# Final",
      "tail",
    ].join("\n");

    const headings = parseMarkdownHeadings(Text.of(docText.split("\n")));
    expect(headings.map((h) => h.fingerprint)).toEqual([
      "1:Project#0",
      "2:Todo#0",
      "2:Todo#1",
      "1:EmptyNext#0",
      "1:Final#0",
    ]);

    // `# Project` spans down to the line before `# EmptyNext`.
    expect(headings[0].foldable).toBe(true);
    expect(docText.slice(headings[0].foldFrom, headings[0].foldTo)).toContain(
      "- item 2"
    );

    // `# EmptyNext` is immediately followed by `# Final`, so nothing to fold.
    expect(headings[3].foldable).toBe(false);
    expect(headings[4].foldable).toBe(true);
  });

  it("restores and collects folded heading fingerprints roundtrip", () => {
    const docText = [
      "# Alpha",
      "body a",
      "## Sub",
      "body sub",
      "# Beta",
      "body b",
    ].join("\n");

    let state = EditorState.create({
      doc: docText,
      extensions: [createHeadingFoldExtension()],
    });
    const fakeView = {
      get state() {
        return state;
      },
      dispatch(spec: Parameters<EditorState["update"]>[0]) {
        state = state.update(spec).state;
      },
    } as unknown as EditorView;

    applyFoldedHeadingFingerprints(fakeView, ["2:Sub#0", "1:Beta#0"]);
    expect(collectFoldedHeadingFingerprints(state)).toEqual([
      "2:Sub#0",
      "1:Beta#0",
    ]);
  });
});
