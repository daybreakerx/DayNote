import {
  type Dispatch,
  type MutableRefObject,
  type RefObject,
  type SetStateAction,
  useEffect,
} from "react";
import { cheatsheetBridge } from "../../lib/bridge";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import type { DockEdge, DockVisualState, TabSummary } from "../../types/note";
import { fireAndForget } from "./noteUtils";

interface UseNoteShortcutsParams {
  currentNoteIdRef: MutableRefObject<string>;
  tabsRef: MutableRefObject<TabSummary[]>;
  handleSwitchTabRef: MutableRefObject<(targetNoteId: string) => Promise<void>>;
  handleCreateTabRef: MutableRefObject<() => Promise<void>>;
  handleCloseTabRef: MutableRefObject<(targetNoteId: string) => Promise<void>>;
  menuOpen: boolean;
  setMenuOpen: Dispatch<SetStateAction<boolean>>;
  menuPopoverRef: RefObject<HTMLDivElement | null>;
  moreButtonRef: RefObject<HTMLButtonElement | null>;
  overflowOpen: boolean;
  overflowPopoverRef: RefObject<HTMLDivElement | null>;
  overflowButtonRef: RefObject<HTMLButtonElement | null>;
  collapsedPopupKindRef: MutableRefObject<NotePopupKind | null>;
  closeOverflow: (withCooldown?: boolean) => void;
  hideCollapsedOverflowPopup: (withCooldown?: boolean) => void;
  editingTitle: boolean;
  beginTitleEdit: () => void;
  dockEdge: DockEdge | null;
  dockVisualState: DockVisualState;
  hideDockedNote: () => void;
}

export function useNoteShortcuts({
  currentNoteIdRef,
  tabsRef,
  handleSwitchTabRef,
  handleCreateTabRef,
  handleCloseTabRef,
  menuOpen,
  setMenuOpen,
  menuPopoverRef,
  moreButtonRef,
  overflowOpen,
  overflowPopoverRef,
  overflowButtonRef,
  collapsedPopupKindRef,
  closeOverflow,
  hideCollapsedOverflowPopup,
  editingTitle,
  beginTitleEdit,
  dockEdge,
  dockVisualState,
  hideDockedNote,
}: UseNoteShortcutsParams) {
  // Capture-phase keyboard shortcuts (before CodeMirror handles them):
  // Ctrl/Cmd+/, Ctrl/Cmd+T, Ctrl/Cmd+W, Ctrl+Tab / Ctrl+Shift+Tab, Ctrl/Cmd+1..9.
  useEffect(() => {
    const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform);
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      const primaryMod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;

      if (primaryMod && !e.altKey && !e.shiftKey && (e.key === "/" || e.code === "Slash")) {
        e.preventDefault();
        e.stopPropagation();
        fireAndForget(cheatsheetBridge.openWindow());
        return;
      }

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        (e.key.toLowerCase() === "t" || e.code === "KeyT")
      ) {
        e.preventDefault();
        e.stopPropagation();
        void handleCreateTabRef.current();
        return;
      }

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        (e.key.toLowerCase() === "w" || e.code === "KeyW")
      ) {
        e.preventDefault();
        e.stopPropagation();
        void handleCloseTabRef.current(currentNoteIdRef.current);
        return;
      }

      if (e.ctrlKey && !e.metaKey && !e.altKey && e.key === "Tab" && tabsRef.current.length >= 2) {
        e.preventDefault();
        e.stopPropagation();
        const list = tabsRef.current;
        const curIdx = list.findIndex((t) => t.id === currentNoteIdRef.current);
        const baseIdx = Math.max(curIdx, 0);
        const nextIdx = e.shiftKey
          ? (baseIdx - 1 + list.length) % list.length
          : (baseIdx + 1) % list.length;
        const target = list[nextIdx];
        if (target) {
          void handleSwitchTabRef.current(target.id);
        }
        return;
      }

      if (primaryMod && !e.altKey && !e.shiftKey && tabsRef.current.length >= 2) {
        let digit: number | null = null;
        if (/^[1-9]$/.test(e.key)) {
          digit = Number(e.key);
        } else if (/^Digit[1-9]$/.test(e.code)) {
          digit = Number(e.code.slice(5));
        }
        if (digit !== null) {
          e.preventDefault();
          e.stopPropagation();
          const target = tabsRef.current[digit - 1];
          if (target) {
            void handleSwitchTabRef.current(target.id);
          }
        }
      }
    };
    window.addEventListener("keydown", onCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onCaptureKeyDown, true);
    };
  }, [currentNoteIdRef, handleCloseTabRef, handleCreateTabRef, handleSwitchTabRef, tabsRef]);

  // Close popovers on outside click; handle F2 (rename) and Esc (overflow -> menu -> quick-hide docked note)
  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (!target) return;
      if (
        menuOpen &&
        menuPopoverRef.current &&
        !menuPopoverRef.current.contains(target) &&
        !moreButtonRef.current?.contains(target)
      ) {
        setMenuOpen(false);
      }
      if (
        overflowOpen &&
        overflowPopoverRef.current &&
        !overflowPopoverRef.current.contains(target) &&
        !overflowButtonRef.current?.contains(target)
      ) {
        closeOverflow(false);
      }
      if (
        collapsedPopupKindRef.current === "overflow-tabs" &&
        !overflowButtonRef.current?.contains(target)
      ) {
        hideCollapsedOverflowPopup(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.key === "F2" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.isComposing
      ) {
        if (!editingTitle) {
          e.preventDefault();
          setMenuOpen(false);
          closeOverflow(false);
          hideCollapsedOverflowPopup(false);
          beginTitleEdit();
        }
        return;
      }
      if (e.key !== "Escape") return;
      if (overflowOpen) {
        closeOverflow(false);
        return;
      }
      if (collapsedPopupKindRef.current === "overflow-tabs") {
        hideCollapsedOverflowPopup(true);
        return;
      }
      if (menuOpen) {
        setMenuOpen(false);
        return;
      }
      if (editingTitle) return;
      if (dockEdge && dockVisualState === "expanded") {
        hideDockedNote();
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [
    beginTitleEdit,
    closeOverflow,
    collapsedPopupKindRef,
    dockEdge,
    dockVisualState,
    editingTitle,
    hideCollapsedOverflowPopup,
    hideDockedNote,
    menuOpen,
    menuPopoverRef,
    moreButtonRef,
    overflowButtonRef,
    overflowOpen,
    overflowPopoverRef,
    setMenuOpen,
  ]);
}
