import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, RangeSetBuilder } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  type EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";

const ORDERED_LIST_MARK_DECO = Decoration.mark({
  class: "cm-lp-ordered-mark",
});

export function buildOrderedListMarkerDecorations(
  state: EditorState,
  ranges: readonly { readonly from: number; readonly to: number }[]
): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const tree = syntaxTree(state);

  for (const { from, to } of ranges) {
    tree.iterate({
      from,
      to,
      enter(node) {
        if (node.name !== "ListMark") return;
        const listItem = node.node.parent;
        const listParent = listItem?.parent;
        if (
          listItem?.name === "ListItem" &&
          listParent?.name === "OrderedList" &&
          !listItem.getChild("Task")
        ) {
          builder.add(node.from, node.to, ORDERED_LIST_MARK_DECO);
        }
      },
    });
  }

  return builder.finish();
}

export function createOrderedListMarkerExtension(): Extension {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;

      constructor(view: EditorView) {
        this.decorations = buildOrderedListMarkerDecorations(
          view.state,
          view.visibleRanges
        );
      }

      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.viewportChanged ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildOrderedListMarkerDecorations(
            update.state,
            update.view.visibleRanges
          );
        }
      }
    },
    {
      decorations: (plugin) => plugin.decorations,
    }
  );
}
