import { useCallback, useEffect, useRef, useState } from "react";
import { cheatsheetBridge, noteBridge, notePopupBridge, settingsBridge } from "../lib/bridge";
import type { NotePopupKind } from "../lib/bridge/notePopupBridge";
import { isWin10CssFrame } from "../lib/windowFrame";
import {
  type DockEdge,
  type DockHideMode,
  type DockStatePayload,
  NOTE_THEMES,
  type Note,
  type NoteColor,
  type TabSummary,
} from "../types/note";
import { formatShortcutLabel, type ShortcutConfig } from "../types/settings";
import { MarkdownEditor, type MarkdownEditorHandle } from "./ui/MarkdownEditor";
import { NoteDockHiddenOverlays, NoteStatusBanners } from "./note/NoteDragOverlays";
import { NoteHeader } from "./note/NoteHeader";
import {
  buildNoteThemeVars,
  computeDockOverlayVisibility,
  fireAndForget,
  getErrorMessage,
  type TabDragState,
  toDefaultTabs,
} from "./note/noteUtils";
import { useDockHoldOpen, useNoteDockState } from "./note/useNoteDockState";
import { useNotePersistenceAndSync } from "./note/useNotePersistenceAndSync";
import { useNotePopups } from "./note/useNotePopups";
import { useNoteShortcuts } from "./note/useNoteShortcuts";
import { useNoteTabs } from "./note/useNoteTabs";
import { useNoteTitleEdit } from "./note/useNoteTitleEdit";
import { useTabDragAndDetach } from "./note/useTabDragAndDetach";

interface StickyNoteWindowProps {
  windowLabel?: string;
  initialGroupId?: string | null;
  initialNote: Note;
  initialTabs?: TabSummary[];
  initialPinned?: boolean;
  initialCollapsed?: boolean;
  initialDockState?: DockStatePayload;
  autoFocusTitle?: boolean;
  initialShortcuts?: ShortcutConfig;
  initialDockHideMode?: DockHideMode;
  initialDockStripWidth?: number;
  initialDockPeekWidth?: number;
  initialDockHandleLength?: number;
  initialNoteFontSize?: number;
}

export function StickyNoteWindow({
  windowLabel,
  initialGroupId = null,
  initialNote,
  initialTabs,
  initialPinned,
  initialCollapsed,
  initialDockState,
  autoFocusTitle = false,
  initialShortcuts,
  initialDockHideMode,
  initialDockPeekWidth,
  initialDockHandleLength,
  initialNoteFontSize,
}: StickyNoteWindowProps) {
  const win10Frame = isWin10CssFrame();
  const effectiveWindowLabel = windowLabel || `note-${initialNote.meta.id}`;
  const initialDockEdge: DockEdge | null =
    initialDockState !== undefined
      ? initialDockState.dockEdge
      : (initialNote.meta.dockEdge ?? null);

  const [note, setNote] = useState<Note>(initialNote);
  const [groupId, setGroupId] = useState<string | null>(initialGroupId);
  const [tabs, setTabs] = useState<TabSummary[]>(() =>
    initialTabs && initialTabs.length > 0 ? initialTabs : toDefaultTabs(initialNote)
  );
  const [pinned, setPinned] = useState<boolean>(initialPinned ?? initialNote.meta.pinned);
  const [collapsed, setCollapsed] = useState<boolean>(
    initialCollapsed ?? initialNote.meta.collapsed
  );
  const [menuOpen, setMenuOpen] = useState(false);
  const [collapsedPopupKind, setCollapsedPopupKind] = useState<NotePopupKind | null>(null);

  const windowRootRef = useRef<HTMLDivElement | null>(null);
  const headerRef = useRef<HTMLElement | null>(null);
  const actionsRef = useRef<HTMLDivElement | null>(null);
  const editorRef = useRef<MarkdownEditorHandle | null>(null);
  const expandedHeightRef = useRef<number>(Math.max(initialNote.meta.height, 260));
  const lastTypingAtRef = useRef(0);

  const currentNoteIdRef = useRef(note.meta.id);
  currentNoteIdRef.current = note.meta.id;
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const collapsedRef = useRef(collapsed);
  collapsedRef.current = collapsed;
  const noteWidthRef = useRef(note.meta.width);
  noteWidthRef.current = note.meta.width;
  const menuOpenRef = useRef(menuOpen);
  menuOpenRef.current = menuOpen;
  const collapsedPopupKindRef = useRef<NotePopupKind | null>(null);
  collapsedPopupKindRef.current = collapsedPopupKind;
  // Captures an already-open focused popup kind on pointerdown so its blur-close
  // before click does not make the subsequent click handler reopen it.
  const suppressPopupReopenKindRef = useRef<NotePopupKind | null>(null);
  const tabDragRef = useRef<TabDragState | null>(null);
  const refreshNoteTitlesRef = useRef<() => Promise<void>>(async () => {});
  const cancelHoverIntentRef = useRef<() => void>(() => {});
  const clearSyncAlertBeforeOverflowRef = useRef<(closeExpanded: boolean) => void>(() => {});

  const updateCollapsedPopupKind = useCallback((next: NotePopupKind | null) => {
    collapsedPopupKindRef.current = next;
    setCollapsedPopupKind(next);
  }, []);

  const titleState = useNoteTitleEdit({
    noteId: note.meta.id,
    noteTitle: note.meta.title,
    autoFocusTitle,
    currentNoteIdRef,
    lastTypingAtRef,
    setNote,
    setTabs,
    refreshNoteTitlesRef,
    cancelHoverIntentRef,
  });

  const dock = useNoteDockState({
    effectiveWindowLabel,
    initialDockEdge,
    initialDockState,
    initialDockHideMode,
    initialDockPeekWidth,
    initialDockHandleLength,
    setNote,
  });

  const persistence = useNotePersistenceAndSync({
    effectiveWindowLabel,
    initialNoteTitle: initialNote.meta.title,
    note,
    setNote,
    setTabs,
    currentNoteIdRef,
    noteWidthRef,
    collapsed,
    collapsedRef,
    setCollapsed,
    expandedHeightRef,
    dockVisualState: dock.dockVisualState,
    titleEditingRef: titleState.titleEditingRef,
    setTitleDraft: titleState.setTitleDraft,
    showTitleError: titleState.showTitleError,
    lastTypingAtRef,
    notifyTypingActivity: dock.notifyTypingActivity,
    editorRef,
    initialShortcuts,
    initialDockHideMode,
    initialDockStateHideMode: initialDockState?.dockHideMode,
    initialDockPeekWidth,
    initialDockHandleLength,
    initialNoteFontSize,
    setDockHideMode: dock.setDockHideMode,
    setDockPeekWidth: dock.setDockPeekWidth,
    setDockHandleLength: dock.setDockHandleLength,
  });
  refreshNoteTitlesRef.current = persistence.refreshNoteTitles;

  const tabsCtrl = useNoteTabs({
    effectiveWindowLabel,
    initialNoteWidth: initialNote.meta.width,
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
    dockEdge: dock.dockEdge,
    dockEdgeRef: dock.dockEdgeRef,
    dockVisualState: dock.dockVisualState,
    dockVisualStateRef: dock.dockVisualStateRef,
    syncDockEdgeFromPayload: dock.syncDockEdgeFromPayload,
    editingTitle: titleState.editingTitle,
    setEditingTitle: titleState.setEditingTitle,
    titleEditingRef: titleState.titleEditingRef,
    setTitleDraft: titleState.setTitleDraft,
    showTitleError: titleState.showTitleError,
    currentNoteIdRef,
    lastTypingAtRef,
    deletingRef: persistence.deletingRef,
    isBufferProtected: persistence.isBufferProtected,
    flushContentSave: persistence.flushContentSave,
    refreshNoteTitles: persistence.refreshNoteTitles,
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
  cancelHoverIntentRef.current = tabsCtrl.overflow.cancelHoverIntent;

  const { tabDrag, handleTabPointerDown } = useTabDragAndDetach({
    effectiveWindowLabel,
    editingTitle: titleState.editingTitle,
    windowRootRef,
    headerRef,
    tabsRef,
    tabDragRef,
    closeOverflow: tabsCtrl.overflow.closeOverflow,
    hideCollapsedOverflowPopup: tabsCtrl.overflow.hideCollapsedOverflowPopup,
    setMenuOpen,
    flushContentSave: persistence.flushContentSave,
    applyWindowTabsPayload: tabsCtrl.applyWindowTabsPayload,
    handleSwitchTab: tabsCtrl.handleSwitchTab,
    handleDetachTab: tabsCtrl.handleDetachTab,
  });

  const handleNewNote = useCallback(async () => {
    try {
      if (persistence.newNoteMode === "tab") {
        await tabsCtrl.handleCreateTab();
        return;
      }
      await noteBridge.createNote({
        color: note.meta.color,
        anchorNoteId: note.meta.id,
      });
      await persistence.refreshNoteTitles();
    } catch (error) {
      titleState.showTitleError(getErrorMessage(error));
    }
  }, [
    note.meta.color,
    note.meta.id,
    persistence.newNoteMode,
    persistence.refreshNoteTitles,
    tabsCtrl.handleCreateTab,
    titleState.showTitleError,
  ]);

  const handleTogglePin = useCallback(async () => {
    const nextPinned = !pinned;
    setPinned(nextPinned);
    try {
      const payload = await noteBridge.patchWindowMeta(effectiveWindowLabel, {
        pinned: nextPinned,
      });
      tabsCtrl.applyWindowTabsPayload(payload);
    } catch (error) {
      setPinned(!nextPinned);
      titleState.showTitleError(getErrorMessage(error));
    }
  }, [effectiveWindowLabel, pinned, tabsCtrl.applyWindowTabsPayload, titleState.showTitleError]);

  const handleToggleCollapse = useCallback(async () => {
    setMenuOpen(false);
    tabsCtrl.overflow.closeOverflow(false);
    tabsCtrl.overflow.hideCollapsedOverflowPopup(false);
    if (collapsedPopupKindRef.current !== null) {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    const nextCollapsed = !collapsed;
    if (nextCollapsed && typeof window !== "undefined" && window.innerHeight > 60) {
      expandedHeightRef.current = Math.max(window.innerHeight, 220);
    }
    setCollapsed(nextCollapsed);
    try {
      const payload = await noteBridge.patchWindowMeta(effectiveWindowLabel, {
        collapsed: nextCollapsed,
      });
      tabsCtrl.applyWindowTabsPayload(payload);
      await noteBridge.setWindowHeight(
        payload.activeNote.meta.width,
        nextCollapsed ? 44 : expandedHeightRef.current
      );
    } catch (error) {
      setCollapsed(!nextCollapsed);
      titleState.showTitleError(getErrorMessage(error));
    }
  }, [
    collapsed,
    effectiveWindowLabel,
    tabsCtrl.applyWindowTabsPayload,
    tabsCtrl.overflow.closeOverflow,
    tabsCtrl.overflow.hideCollapsedOverflowPopup,
    titleState.showTitleError,
    updateCollapsedPopupKind,
  ]);

  const handleColorChange = useCallback(
    async (color: NoteColor) => {
      setMenuOpen(false);
      const updated = await noteBridge.patchNote(note.meta.id, { color });
      setNote((prev) =>
        prev.meta.id === updated.meta.id ? { ...prev, meta: updated.meta } : prev
      );
      setTabs((prev) => prev.map((t) => (t.id === updated.meta.id ? { ...t, color } : t)));
    },
    [note.meta.id]
  );

  const handleDeleteNoteById = useCallback(
    async (targetNoteId: string) => {
      persistence.deletingRef.current = true;
      persistence.discardNoteBuffer(targetNoteId);
      setMenuOpen(false);
      tabsCtrl.overflow.closeOverflow(false);
      try {
        await noteBridge.deleteNote(targetNoteId);
        void persistence.refreshNoteTitles();
      } catch (error) {
        persistence.deletingRef.current = false;
        titleState.showTitleError(getErrorMessage(error));
      }
    },
    [
      persistence.deletingRef,
      persistence.discardNoteBuffer,
      persistence.refreshNoteTitles,
      tabsCtrl.overflow.closeOverflow,
      titleState.showTitleError,
    ]
  );

  const newNoteTabShortcut = formatShortcutLabel("CmdOrCtrl+T") || "Ctrl+T";
  const cheatSheetShortcut = formatShortcutLabel("CmdOrCtrl+Slash") || "Ctrl+/";

  const popups = useNotePopups({
    effectiveWindowLabel,
    note,
    isMultiTab: tabsCtrl.isMultiTab,
    collapsed,
    collapsedRef,
    syncSnapshot: persistence.syncSnapshot,
    setSyncSnapshot: persistence.setSyncSnapshot,
    welcomeCloudGuideDismissed: persistence.welcomeCloudGuideDismissed,
    setWelcomeCloudGuideDismissed: persistence.setWelcomeCloudGuideDismissed,
    newNoteTabShortcut,
    cheatSheetShortcut,
    menuOpen,
    setMenuOpen,
    collapsedPopupKindRef,
    updateCollapsedPopupKind,
    suppressPopupReopenKindRef,
    clearSyncAlertBeforeOverflowRef,
    closeOverflow: tabsCtrl.overflow.closeOverflow,
    clearCollapsedOverflowCloseTimer: tabsCtrl.overflow.clearCollapsedOverflowCloseTimer,
    resetCollapsedOverflowState: tabsCtrl.overflow.resetCollapsedOverflowState,
    setCollapsedOverflowHovered: tabsCtrl.overflow.setCollapsedOverflowHovered,
    scheduleCollapsedOverflowClose: tabsCtrl.overflow.scheduleCollapsedOverflowClose,
    onColorChange: handleColorChange,
    onRename: titleState.beginTitleEdit,
    onNewTab: tabsCtrl.handleCreateTab,
    onToggleCollapse: handleToggleCollapse,
    onDetachTab: (targetId) => tabsCtrl.handleDetachTab(targetId),
    onMergeAll: tabsCtrl.handleMergeAll,
    onDeleteNote: (targetId) => {
      void handleDeleteNoteById(targetId);
    },
    onSwitchTab: tabsCtrl.handleSwitchTab,
    onCloseTab: tabsCtrl.handleCloseTab,
  });

  useDockHoldOpen(
    effectiveWindowLabel,
    menuOpen ||
      titleState.editingTitle ||
      tabsCtrl.overflow.overflowOpen ||
      popups.statusPopups.syncAlertOpen ||
      collapsedPopupKind !== null
  );

  useNoteShortcuts({
    currentNoteIdRef,
    tabsRef,
    handleSwitchTabRef: tabsCtrl.handleSwitchTabRef,
    handleCreateTabRef: tabsCtrl.handleCreateTabRef,
    handleCloseTabRef: tabsCtrl.handleCloseTabRef,
    menuOpen,
    setMenuOpen,
    menuPopoverRef: popups.menuPopoverRef,
    moreButtonRef: popups.moreButtonRef,
    overflowOpen: tabsCtrl.overflow.overflowOpen,
    overflowPopoverRef: tabsCtrl.overflow.overflowPopoverRef,
    overflowButtonRef: tabsCtrl.overflow.overflowButtonRef,
    collapsedPopupKindRef,
    closeOverflow: tabsCtrl.overflow.closeOverflow,
    hideCollapsedOverflowPopup: tabsCtrl.overflow.hideCollapsedOverflowPopup,
    editingTitle: titleState.editingTitle,
    beginTitleEdit: titleState.beginTitleEdit,
    dockEdge: dock.dockEdge,
    dockVisualState: dock.dockVisualState,
    hideDockedNote: dock.hideDockedNote,
  });

  const theme = NOTE_THEMES[note.meta.color] ?? NOTE_THEMES.yellow;

  // Sync document background with active tab theme so window resize never flashes a previous tab color,
  // while keeping Win10 CSS rounded frames genuinely transparent at the outer corners.
  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.style.backgroundColor = win10Frame ? "transparent" : theme.bg;
    }
  }, [theme.bg, win10Frame]);

  const { showStripDockOverlay, showWebDockHandleOverlay } = computeDockOverlayVisibility(
    dock.dockEdge,
    dock.dockVisualState,
    dock.dockHideMode
  );

  const themeVars = buildNoteThemeVars(theme, persistence.noteFontSize, showWebDockHandleOverlay);

  return (
    <div
      ref={windowRootRef}
      data-window-label={effectiveWindowLabel}
      data-group-id={groupId ?? undefined}
      className={`group/win relative flex h-full w-full flex-col overflow-hidden select-none ${
        win10Frame ? "rounded-[10px]" : ""
      }`}
      style={themeVars}
    >
      <style>{`@keyframes daynote-title-error-in {
        0% { opacity: 0; transform: translateY(-4px); }
        100% { opacity: 1; transform: translateY(0); }
      }
      @keyframes daynote-guide-pulse {
        0%, 100% { transform: scale(1); opacity: 0.92; }
        50% { transform: scale(1.12); opacity: 1; }
      }`}</style>

      <NoteHeader
        headerRef={headerRef}
        actionsRef={actionsRef}
        noteId={note.meta.id}
        noteTitle={note.meta.title}
        noteColor={note.meta.color}
        theme={theme}
        isMultiTab={tabsCtrl.isMultiTab}
        totalTabsCount={tabs.length}
        topTabs={tabsCtrl.topTabs}
        overflowTabs={tabsCtrl.overflowTabs}
        pinned={pinned}
        collapsed={collapsed}
        dockEdge={dock.dockEdge}
        autoHidePaused={dock.autoHidePaused}
        mergePreview={dock.mergePreview}
        tabDrag={tabDrag}
        singlePlusIsTab={persistence.newNoteMode === "tab"}
        newNoteTabShortcut={newNoteTabShortcut}
        newNoteShortcut={persistence.shortcuts.newNote}
        cheatSheetShortcut={cheatSheetShortcut}
        titleEdit={titleState}
        menu={{
          menuOpen,
          collapsedPopupKind,
          menuPopoverRef: popups.menuPopoverRef,
          moreButtonRef: popups.moreButtonRef,
          onMoreButtonPointerDown: popups.handleMoreButtonPointerDown,
          onMoreButtonClick: popups.handleMoreButtonClick,
          onSelectColor: (color) => void handleColorChange(color),
          onRenameFromMenu: () => {
            setMenuOpen(false);
            titleState.beginTitleEdit();
          },
          onOpenCheatSheet: () => {
            setMenuOpen(false);
            fireAndForget(cheatsheetBridge.openWindow());
          },
          onOpenSettings: () => {
            setMenuOpen(false);
            fireAndForget(settingsBridge.openWindow());
          },
          onConfirmDelete: () => void handleDeleteNoteById(note.meta.id),
        }}
        statusPopovers={popups.statusPopups}
        overflow={tabsCtrl.overflow}
        actions={{
          onTabPointerDown: handleTabPointerDown,
          onSwitchTab: (tabId) => void tabsCtrl.handleSwitchTab(tabId),
          onCloseTab: (tabId) => void tabsCtrl.handleCloseTab(tabId),
          onCreateTab: () => void tabsCtrl.handleCreateTab(),
          onDetachTab: () => void tabsCtrl.handleDetachTab(note.meta.id),
          onMergeAll: () => void tabsCtrl.handleMergeAll(),
          onNewNote: () => void handleNewNote(),
          onToggleDock: () => void dock.handleToggleDock(),
          onToggleAutoHidePause: () => void dock.handleToggleAutoHidePause(),
          onTogglePin: () => void handleTogglePin(),
          onToggleCollapse: () => void handleToggleCollapse(),
          onHideWindow: tabsCtrl.handleHideWindow,
        }}
      />

      <NoteStatusBanners
        mergePreview={dock.mergePreview}
        tabDrag={tabDrag}
        collapsed={collapsed}
        theme={theme}
        titleError={titleState.titleError}
        unsavedError={persistence.unsavedErrorsByNote[note.meta.id]}
      />

      {/* Keep MarkdownEditor mounted even when collapsed or docked-hidden to preserve undo history & scroll */}
      <main className={collapsed ? "hidden" : "relative min-h-0 flex-1 select-text"}>
        <MarkdownEditor
          ref={editorRef}
          key={note.meta.id}
          value={note.content}
          onChange={persistence.scheduleContentSave}
          isDark={theme.isDark}
          onOpenLink={persistence.handleOpenLink}
          onOpenWikilink={persistence.handleOpenWikilink}
          noteTitles={persistence.noteTitles}
          onPasteImage={persistence.handlePasteImage}
          onPasteImageError={titleState.showTitleError}
          resolveImageSrc={persistence.handleResolveImageSrc}
          initialFoldedHeadings={note.meta.foldedHeadings}
          onFoldedHeadingsChange={persistence.handleFoldedHeadingsChange}
          onSelectionHoldChange={dock.handleSelectionHoldChange}
        />
        {persistence.noteFontBadge && (
          <div
            aria-live="polite"
            className="pointer-events-none absolute bottom-2.5 left-3 z-30 rounded-full border px-2 py-0.5 font-mono text-[10.5px] font-medium shadow-xs"
            style={{
              backgroundColor: theme.headerBg,
              borderColor: theme.border,
              color: theme.text,
            }}
          >
            {persistence.noteFontBadge}
          </div>
        )}
      </main>

      <NoteDockHiddenOverlays
        showStripDockOverlay={showStripDockOverlay}
        showWebDockHandleOverlay={showWebDockHandleOverlay}
        dockEdge={dock.dockEdge}
        dockHandleMetrics={dock.dockHandleMetrics}
        dockPeekWidth={dock.dockPeekWidth}
        dockHandleLength={dock.dockHandleLength}
        tabs={tabs}
        theme={theme}
      />
    </div>
  );
}
