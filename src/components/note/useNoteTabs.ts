import {
  type Dispatch,
  type MutableRefObject,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { noteBridge } from "../../lib/bridge";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import { t as tGlobal } from "../../lib/i18n";
import { computeTopTabLayout, computeVisibleSlotsForNewTab } from "../../lib/tabLayout";
import type {
  DockEdge,
  DockVisualState,
  Note,
  TabSummary,
  WindowTabsPayload,
} from "../../types/note";
import { fireAndForget, getErrorMessage, type TabDragState, toDefaultTabs } from "./noteUtils";
import { useNoteOverflow } from "./useNoteOverflow";

interface UseNoteTabsParams {
  effectiveWindowLabel: string;
  initialNoteWidth: number;
  note: Note;
  setNote: Dispatch<SetStateAction<Note>>;
  tabs: TabSummary[];
  setTabs: Dispatch<SetStateAction<TabSummary[]>>;
  tabsRef: MutableRefObject<TabSummary[]>;
  setGroupId: Dispatch<SetStateAction<string | null>>;
  setPinned: Dispatch<SetStateAction<boolean>>;
  collapsed: boolean;
  collapsedRef: MutableRefObject<boolean>;
  setCollapsed: Dispatch<SetStateAction<boolean>>;
  dockEdge: DockEdge | null;
  dockEdgeRef: MutableRefObject<DockEdge | null>;
  dockVisualState: DockVisualState;
  dockVisualStateRef: MutableRefObject<DockVisualState>;
  syncDockEdgeFromPayload: (edge: DockEdge | null) => void;
  editingTitle: boolean;
  setEditingTitle: Dispatch<SetStateAction<boolean>>;
  titleEditingRef: MutableRefObject<boolean>;
  setTitleDraft: Dispatch<SetStateAction<string>>;
  showTitleError: (message: string) => void;
  currentNoteIdRef: MutableRefObject<string>;
  lastTypingAtRef: MutableRefObject<number>;
  deletingRef: MutableRefObject<boolean>;
  isBufferProtected: (noteId: string) => boolean;
  flushContentSave: (flushCloudSync?: boolean) => Promise<boolean>;
  refreshNoteTitles: () => Promise<void>;
  headerRef: RefObject<HTMLElement | null>;
  actionsRef: RefObject<HTMLDivElement | null>;
  menuOpenRef: MutableRefObject<boolean>;
  setMenuOpen: Dispatch<SetStateAction<boolean>>;
  collapsedPopupKindRef: MutableRefObject<NotePopupKind | null>;
  updateCollapsedPopupKind: (next: NotePopupKind | null) => void;
  suppressPopupReopenKindRef: MutableRefObject<NotePopupKind | null>;
  tabDragRef: MutableRefObject<TabDragState | null>;
  clearSyncAlertBeforeOverflowRef: MutableRefObject<(closeExpanded: boolean) => void>;
}

export function useNoteTabs({
  effectiveWindowLabel,
  initialNoteWidth,
  note,
  setNote,
  tabs,
  setTabs,
  tabsRef,
  setGroupId,
  setPinned,
  collapsed,
  collapsedRef,
  setCollapsed,
  dockEdge,
  dockEdgeRef,
  dockVisualState,
  dockVisualStateRef,
  syncDockEdgeFromPayload,
  editingTitle,
  setEditingTitle,
  titleEditingRef,
  setTitleDraft,
  showTitleError,
  currentNoteIdRef,
  lastTypingAtRef,
  deletingRef,
  isBufferProtected,
  flushContentSave,
  refreshNoteTitles,
  headerRef,
  actionsRef,
  menuOpenRef,
  setMenuOpen,
  collapsedPopupKindRef,
  updateCollapsedPopupKind,
  suppressPopupReopenKindRef,
  tabDragRef,
  clearSyncAlertBeforeOverflowRef,
}: UseNoteTabsParams) {
  const [headerContentWidth, setHeaderContentWidth] = useState<number>(() =>
    Math.max(220, initialNoteWidth - 14)
  );
  const visibleCountRef = useRef(1);
  const headerContentWidthRef = useRef(headerContentWidth);
  headerContentWidthRef.current = headerContentWidth;

  const isMultiTab = tabs.length >= 2;
  const topTabLayout = useMemo(
    () =>
      computeTopTabLayout({
        tabs,
        activeTabId: note.meta.id,
        headerContentWidth,
        docked: dockEdge !== null,
        editingTitle,
      }),
    [tabs, note.meta.id, headerContentWidth, dockEdge, editingTitle]
  );
  const topTabs = topTabLayout.visible;
  const overflowTabs = topTabLayout.overflow;
  visibleCountRef.current = topTabLayout.visibleCount;

  // Track the header's actual content width to dynamically decide how many tabs fit.
  useEffect(() => {
    const el = headerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (typeof width === "number" && Number.isFinite(width) && width > 0) {
        setHeaderContentWidth(width);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [headerRef]);

  const overflow = useNoteOverflow({
    noteColor: note.meta.color,
    overflowTabs,
    topTabLayout,
    headerContentWidth,
    collapsed,
    collapsedRef,
    dockVisualState,
    dockVisualStateRef,
    titleEditingRef,
    lastTypingAtRef,
    headerRef,
    actionsRef,
    menuOpenRef,
    setMenuOpen,
    collapsedPopupKindRef,
    updateCollapsedPopupKind,
    suppressPopupReopenKindRef,
    tabDragRef,
    clearSyncAlertBeforeOverflowRef,
  });

  const { closeOverflow } = overflow;

  const applyWindowTabsPayload = useCallback(
    (payload: WindowTabsPayload) => {
      if (!payload?.activeNote) return;
      if (payload.windowLabel && payload.windowLabel !== effectiveWindowLabel) {
        return;
      }

      const nextTabs =
        payload.tabs && payload.tabs.length > 0 ? payload.tabs : toDefaultTabs(payload.activeNote);
      const isSameNote = currentNoteIdRef.current === payload.activeNote.meta.id;

      setGroupId(payload.groupId ?? null);
      setTabs(nextTabs);
      setPinned(payload.pinned);
      setCollapsed(payload.collapsed);
      syncDockEdgeFromPayload(payload.dockEdge ?? null);
      if (!isSameNote) {
        titleEditingRef.current = false;
        setEditingTitle(false);
        setTitleDraft(payload.activeNote.meta.title);
        deletingRef.current = false;
      } else if (!titleEditingRef.current) {
        setTitleDraft(payload.activeNote.meta.title);
      }

      setNote((prev) => {
        const same = prev.meta.id === payload.activeNote.meta.id;
        const preserveLocal = same && isBufferProtected(prev.meta.id);
        return {
          ...payload.activeNote,
          content: preserveLocal ? prev.content : payload.activeNote.content,
        };
      });
    },
    [
      currentNoteIdRef,
      deletingRef,
      effectiveWindowLabel,
      isBufferProtected,
      setCollapsed,
      setEditingTitle,
      setGroupId,
      setNote,
      setPinned,
      setTabs,
      setTitleDraft,
      syncDockEdgeFromPayload,
      titleEditingRef,
    ]
  );

  // Subscribe to multi-tab window state updates from Rust.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeWindowTabs((payload) => {
          if (!active) return;
          applyWindowTabsPayload(payload);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [applyWindowTabsPayload]);

  const handleSwitchTab = useCallback(
    async (targetNoteId: string) => {
      closeOverflow(true);
      setMenuOpen(false);
      if (targetNoteId === currentNoteIdRef.current) return;
      const saved = await flushContentSave(true);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        const payload = await noteBridge.switchWindowTab(
          effectiveWindowLabel,
          targetNoteId,
          visibleCountRef.current
        );
        applyWindowTabsPayload(payload);
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      currentNoteIdRef,
      effectiveWindowLabel,
      flushContentSave,
      setMenuOpen,
      showTitleError,
    ]
  );

  const handleCreateTab = useCallback(async () => {
    setMenuOpen(false);
    closeOverflow(true);
    const saved = await flushContentSave(false);
    if (!saved) {
      showTitleError(tGlobal("note.unsavedRetry"));
      return;
    }
    try {
      const nextVisibleSlots = computeVisibleSlotsForNewTab({
        tabs: tabsRef.current,
        headerContentWidth: headerContentWidthRef.current,
        docked: dockEdgeRef.current !== null,
        newTabTitle: `${tGlobal("note.defaultTitlePrefix")} 99`,
        newTabColor: note.meta.color,
      });
      const payload = await noteBridge.createTabInWindow(
        effectiveWindowLabel,
        note.meta.color,
        nextVisibleSlots
      );
      applyWindowTabsPayload(payload);
      void refreshNoteTitles();
    } catch (error) {
      showTitleError(getErrorMessage(error));
    }
  }, [
    applyWindowTabsPayload,
    closeOverflow,
    dockEdgeRef,
    effectiveWindowLabel,
    flushContentSave,
    note.meta.color,
    refreshNoteTitles,
    setMenuOpen,
    showTitleError,
    tabsRef,
  ]);

  const handleCloseTab = useCallback(
    async (targetNoteId: string) => {
      setMenuOpen(false);
      closeOverflow(true);
      const saved = await flushContentSave(true);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        await noteBridge.closeTabInWindow(effectiveWindowLabel, targetNoteId);
        void refreshNoteTitles();
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      closeOverflow,
      effectiveWindowLabel,
      flushContentSave,
      refreshNoteTitles,
      setMenuOpen,
      showTitleError,
    ]
  );

  const handleDetachTab = useCallback(
    async (targetNoteId: string, x?: number, y?: number) => {
      setMenuOpen(false);
      closeOverflow(true);
      const saved = await flushContentSave(false);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        const payload = await noteBridge.detachTabToWindow(
          effectiveWindowLabel,
          targetNoteId,
          x,
          y
        );
        applyWindowTabsPayload(payload);
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      effectiveWindowLabel,
      flushContentSave,
      setMenuOpen,
      showTitleError,
    ]
  );

  const handleMergeAll = useCallback(async () => {
    setMenuOpen(false);
    closeOverflow(true);
    const saved = await flushContentSave(false);
    if (!saved) {
      showTitleError(tGlobal("note.unsavedRetry"));
      return;
    }
    try {
      const payload = await noteBridge.mergeAllIntoWindow(effectiveWindowLabel);
      applyWindowTabsPayload(payload);
    } catch (error) {
      showTitleError(getErrorMessage(error));
    }
  }, [
    applyWindowTabsPayload,
    closeOverflow,
    effectiveWindowLabel,
    flushContentSave,
    setMenuOpen,
    showTitleError,
  ]);

  const handleHideWindow = useCallback(() => {
    setMenuOpen(false);
    closeOverflow(false);
    fireAndForget(
      (async () => {
        const saved = await flushContentSave(true);
        if (!saved) {
          showTitleError(tGlobal("note.unsavedRetry"));
          return;
        }
        await noteBridge.hideWindowNotes(effectiveWindowLabel);
      })()
    );
  }, [closeOverflow, effectiveWindowLabel, flushContentSave, setMenuOpen, showTitleError]);

  const handleSwitchTabRef = useRef(handleSwitchTab);
  handleSwitchTabRef.current = handleSwitchTab;
  const handleCreateTabRef = useRef(handleCreateTab);
  handleCreateTabRef.current = handleCreateTab;
  const handleCloseTabRef = useRef(handleCloseTab);
  handleCloseTabRef.current = handleCloseTab;

  return {
    isMultiTab,
    topTabs,
    overflowTabs,
    overflow,
    applyWindowTabsPayload,
    handleSwitchTab,
    handleCreateTab,
    handleCloseTab,
    handleDetachTab,
    handleMergeAll,
    handleHideWindow,
    handleSwitchTabRef,
    handleCreateTabRef,
    handleCloseTabRef,
  };
}
