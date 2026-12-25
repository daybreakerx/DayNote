export interface SelectionHoldController {
  setFocused: (focused: boolean) => boolean;
  setSelectionKey: (key: string | null) => boolean;
  markCopiedOrCut: () => boolean;
  reset: () => boolean;
  isHolding: () => boolean;
}

/**
 * Tracks whether an active, non-empty text selection inside a focused editor
 * should hold a docked sticky note open.
 *
 * - Holds while the editor is focused and has a non-empty selection that has
 *   not yet been consumed by a copy/cut or blur.
 * - Immediately releases on `copy`/`cut`, editor/window `blur`, or clearing
 *   the selection.
 * - Re-acquires only when the selection range changes after being consumed,
 *   so returning focus to a window with a stale selection does not lock it open.
 */
export function createSelectionHoldController(
  onChange?: (holding: boolean) => void
): SelectionHoldController {
  let focused = false;
  let selectionKey: string | null = null;
  let consumedKey: string | null = null;
  let lastEmitted = false;

  const computeHolding = () =>
    focused && selectionKey !== null && selectionKey !== consumedKey;

  const emitIfChanged = () => {
    const next = computeHolding();
    if (next !== lastEmitted) {
      lastEmitted = next;
      onChange?.(next);
    }
    return next;
  };

  return {
    setFocused(nextFocused: boolean) {
      if (focused === nextFocused) return computeHolding();
      focused = nextFocused;
      if (!nextFocused) {
        consumedKey = selectionKey;
      }
      return emitIfChanged();
    },

    setSelectionKey(nextKey: string | null) {
      if (selectionKey === nextKey) return computeHolding();
      selectionKey = nextKey;
      if (nextKey === null || nextKey !== consumedKey) {
        consumedKey = null;
      }
      return emitIfChanged();
    },

    markCopiedOrCut() {
      consumedKey = selectionKey;
      return emitIfChanged();
    },

    reset() {
      focused = false;
      selectionKey = null;
      consumedKey = null;
      return emitIfChanged();
    },

    isHolding: computeHolding,
  };
}
