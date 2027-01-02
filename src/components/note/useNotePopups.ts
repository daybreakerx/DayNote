import {
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
} from "react";
import {
  cheatsheetBridge,
  isTauriRuntime,
  notePopupBridge,
  settingsBridge,
} from "../../lib/bridge";
import type { NotePopupAction, NotePopupKind } from "../../lib/bridge/notePopupBridge";
import type { Note, NoteColor } from "../../types/note";
import type { SyncSnapshot } from "../../types/sync";
import { fireAndForget } from "./noteUtils";
import { useNoteStatusPopups } from "./useNoteStatusPopups";

interface UseNotePopupsParams {
  effectiveWindowLabel: string;
  note: Note;
  isMultiTab: boolean;
  collapsed: boolean;
  collapsedRef: MutableRefObject<boolean>;
  syncSnapshot: SyncSnapshot | null;
  setSyncSnapshot: Dispatch<SetStateAction<SyncSnapshot | null>>;
  welcomeCloudGuideDismissed: boolean;
  setWelcomeCloudGuideDismissed: Dispatch<SetStateAction<boolean>>;
  newNoteTabShortcut: string;
  cheatSheetShortcut: string;
  menuOpen: boolean;
  setMenuOpen: Dispatch<SetStateAction<boolean>>;
  collapsedPopupKindRef: MutableRefObject<NotePopupKind | null>;
  updateCollapsedPopupKind: (next: NotePopupKind | null) => void;
  suppressPopupReopenKindRef: MutableRefObject<NotePopupKind | null>;
  clearSyncAlertBeforeOverflowRef: MutableRefObject<(closeExpanded: boolean) => void>;
  closeOverflow: (withCooldown?: boolean) => void;
  clearCollapsedOverflowCloseTimer: () => void;
  resetCollapsedOverflowState: (alsoCancelHoverIntent?: boolean) => void;
  setCollapsedOverflowHovered: (hovered: boolean) => void;
  scheduleCollapsedOverflowClose: (delayMs?: number) => void;
  onColorChange: (color: NoteColor) => Promise<void>;
  onRename: () => void;
  onNewTab: () => Promise<void>;
  onToggleCollapse: () => Promise<void>;
  onDetachTab: (noteId: string) => Promise<void>;
  onMergeAll: () => Promise<void>;
  onDeleteNote: (noteId: string) => void;
  onSwitchTab: (noteId: string) => Promise<void>;
  onCloseTab: (noteId: string) => Promise<void>;
}

export function useNotePopups({
  effectiveWindowLabel,
  note,
  isMultiTab,
  collapsed,
  collapsedRef,
  syncSnapshot,
  setSyncSnapshot,
  welcomeCloudGuideDismissed,
  setWelcomeCloudGuideDismissed,
  newNoteTabShortcut,
  cheatSheetShortcut,
  menuOpen,
  setMenuOpen,
  collapsedPopupKindRef,
  updateCollapsedPopupKind,
  suppressPopupReopenKindRef,
  clearSyncAlertBeforeOverflowRef,
  closeOverflow,
  clearCollapsedOverflowCloseTimer,
  resetCollapsedOverflowState,
  setCollapsedOverflowHovered,
  scheduleCollapsedOverflowClose,
  onColorChange,
  onRename,
  onNewTab,
  onToggleCollapse,
  onDetachTab,
  onMergeAll,
  onDeleteNote,
  onSwitchTab,
  onCloseTab,
}: UseNotePopupsParams) {
  const menuPopoverRef = useRef<HTMLDivElement | null>(null);
  const moreButtonRef = useRef<HTMLButtonElement | null>(null);
  const popupActionHandlersRef = useRef<(action: NotePopupAction) => void>(() => {});

  const statusPopups = useNoteStatusPopups({
    noteColor: note.meta.color,
    collapsedRef,
    syncSnapshot,
    setSyncSnapshot,
    welcomeCloudGuideDismissed,
    setWelcomeCloudGuideDismissed,
    collapsedPopupKindRef,
    updateCollapsedPopupKind,
    suppressPopupReopenKindRef,
    clearSyncAlertBeforeOverflowRef,
    resetCollapsedOverflowState,
  });

  const {
    syncAlertPopupHoveredRef,
    welcomeGuidePopupHoveredRef,
    clearSyncAlertTimers,
    clearWelcomeGuideTimers,
    scheduleSyncAlertClose,
    scheduleWelcomeGuideClose,
    handleSyncAlertPrimary,
    handleSyncAlertDismiss,
    handleWelcomeGuideLogin,
    handleWelcomeGuideDismiss,
    closeExpandedStatusPopups,
  } = statusPopups;

  // Listen for actions and close notifications from the collapsed external note-popup window
  useEffect(() => {
    let active = true;
    let unsubAction: (() => void) | undefined;
    let unsubClosed: (() => void) | undefined;

    fireAndForget(
      notePopupBridge
        .subscribeAction((action) => {
          if (active) popupActionHandlersRef.current(action);
        })
        .then((fn) => {
          if (active) unsubAction = fn;
          else fn();
        })
    );

    fireAndForget(
      notePopupBridge
        .subscribeClosed((payload) => {
          if (!active || payload.ownerLabel !== effectiveWindowLabel) return;
          syncAlertPopupHoveredRef.current = false;
          resetCollapsedOverflowState(false);
          updateCollapsedPopupKind(null);
        })
        .then((fn) => {
          if (active) unsubClosed = fn;
          else fn();
        })
    );

    return () => {
      active = false;
      unsubAction?.();
      unsubClosed?.();
    };
  }, [
    effectiveWindowLabel,
    resetCollapsedOverflowState,
    syncAlertPopupHoveredRef,
    updateCollapsedPopupKind,
  ]);

  const handleMoreButtonPointerDown = useCallback(() => {
    suppressPopupReopenKindRef.current =
      collapsedRef.current && isTauriRuntime() && collapsedPopupKindRef.current === "more-menu"
        ? "more-menu"
        : null;
  }, [collapsedPopupKindRef, collapsedRef, suppressPopupReopenKindRef]);

  const handleMoreButtonClick = useCallback(() => {
    const suppressed = suppressPopupReopenKindRef.current;
    suppressPopupReopenKindRef.current = null;
    closeOverflow(false);
    resetCollapsedOverflowState(false);
    closeExpandedStatusPopups();
    if (collapsed && isTauriRuntime()) {
      if (suppressed === "more-menu" || collapsedPopupKindRef.current === "more-menu") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      } else {
        const btnEl = moreButtonRef.current;
        if (btnEl) {
          const rect = btnEl.getBoundingClientRect();
          const estHeight = isMultiTab ? 314 : 258;
          updateCollapsedPopupKind("more-menu");
          fireAndForget(
            notePopupBridge.show({
              kind: "more-menu",
              anchorX: rect.left,
              anchorY: rect.top,
              anchorWidth: rect.width,
              anchorHeight: rect.height,
              align: "end",
              width: 214,
              height: estHeight,
              focus: true,
              payload: {
                noteId: note.meta.id,
                color: note.meta.color,
                isMultiTab,
                collapsed: true,
                newNoteTabShortcut,
                cheatSheetShortcut,
              },
            })
          );
        }
      }
      return;
    }
    if (menuOpen) {
      setMenuOpen(false);
    } else {
      setMenuOpen(true);
    }
  }, [
    cheatSheetShortcut,
    closeExpandedStatusPopups,
    closeOverflow,
    collapsed,
    collapsedPopupKindRef,
    isMultiTab,
    menuOpen,
    newNoteTabShortcut,
    note.meta.color,
    note.meta.id,
    resetCollapsedOverflowState,
    setMenuOpen,
    suppressPopupReopenKindRef,
    updateCollapsedPopupKind,
  ]);

  popupActionHandlersRef.current = (action: NotePopupAction) => {
    switch (action.type) {
      case "change-color":
        void onColorChange(action.color);
        break;
      case "rename":
        setMenuOpen(false);
        onRename();
        break;
      case "new-tab":
        void onNewTab();
        break;
      case "toggle-collapse":
        void onToggleCollapse();
        break;
      case "detach-tab":
        void onDetachTab(action.noteId);
        break;
      case "merge-all":
        void onMergeAll();
        break;
      case "open-cheatsheet":
        setMenuOpen(false);
        fireAndForget(cheatsheetBridge.openWindow());
        break;
      case "open-settings":
        setMenuOpen(false);
        fireAndForget(settingsBridge.openWindow());
        break;
      case "delete-note":
        onDeleteNote(action.noteId);
        break;
      case "switch-tab":
        void onSwitchTab(action.noteId);
        break;
      case "close-tab":
        void onCloseTab(action.noteId);
        break;
      case "sync-alert-primary":
        handleSyncAlertPrimary(action.action);
        break;
      case "sync-alert-dismiss":
        handleSyncAlertDismiss(action.alertKey);
        break;
      case "welcome-guide-login":
        handleWelcomeGuideLogin();
        break;
      case "welcome-guide-dismiss":
        handleWelcomeGuideDismiss();
        break;
      case "popup-hover-enter":
        if (collapsedPopupKindRef.current === "overflow-tabs") {
          setCollapsedOverflowHovered(true);
          clearCollapsedOverflowCloseTimer();
        } else if (collapsedPopupKindRef.current === "sync-alert") {
          syncAlertPopupHoveredRef.current = true;
          clearSyncAlertTimers();
        } else if (collapsedPopupKindRef.current === "welcome-guide") {
          welcomeGuidePopupHoveredRef.current = true;
          clearWelcomeGuideTimers();
        }
        break;
      case "popup-hover-leave":
        if (collapsedPopupKindRef.current === "overflow-tabs") {
          setCollapsedOverflowHovered(false);
          scheduleCollapsedOverflowClose(200);
        } else if (collapsedPopupKindRef.current === "sync-alert") {
          syncAlertPopupHoveredRef.current = false;
          scheduleSyncAlertClose();
        } else if (collapsedPopupKindRef.current === "welcome-guide") {
          welcomeGuidePopupHoveredRef.current = false;
          scheduleWelcomeGuideClose();
        }
        break;
    }
  };

  return {
    menuPopoverRef,
    moreButtonRef,
    handleMoreButtonPointerDown,
    handleMoreButtonClick,
    statusPopups,
  };
}
