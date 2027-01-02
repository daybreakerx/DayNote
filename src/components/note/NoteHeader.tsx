import {
  ChevronDown,
  ChevronUp,
  Lock,
  LockOpen,
  MoreHorizontal,
  PanelLeftClose,
  PanelRightClose,
  PanelTopClose,
  Pin,
  X,
} from "lucide-react";
import type { CSSProperties, PointerEvent as ReactPointerEvent, RefObject } from "react";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import type { OverflowOpenMode } from "../../lib/hoverIntent";
import { useI18n } from "../../lib/i18n";
import type { OverflowTabItem, TopTabLayoutItem } from "../../lib/tabLayout";
import type { DockEdge, MergePreviewPayload, NoteColor, NoteTheme } from "../../types/note";
import { Tooltip } from "../ui/Tooltip";
import { NoteMoreMenuContent } from "./NoteMoreMenuContent";
import { NoteOverflowPopover } from "./NoteOverflowPopover";
import { NoteSyncAlertCard } from "./NoteSyncAlertCard";
import {
  type NoteOverflowTriggerBinding,
  type NoteStatusDotsBinding,
  NoteTabStrip,
  type NoteTitleEditBinding,
} from "./NoteTabStrip";
import { NoteWelcomeGuideCard } from "./NoteWelcomeGuideCard";
import { DOCK_EDGE_LABEL_KEY, type TabDragState } from "./noteUtils";
import type { OverflowPopoverPosition } from "./useNoteOverflow";

export interface NoteHeaderMenuBinding {
  menuOpen: boolean;
  collapsedPopupKind: NotePopupKind | null;
  menuPopoverRef: RefObject<HTMLDivElement | null>;
  moreButtonRef: RefObject<HTMLButtonElement | null>;
  onMoreButtonPointerDown: () => void;
  onMoreButtonClick: () => void;
  onSelectColor: (color: NoteColor) => void;
  onRenameFromMenu: () => void;
  onOpenCheatSheet: () => void;
  onOpenSettings: () => void;
  onConfirmDelete: () => void;
}

export interface NoteHeaderStatusPopoversBinding extends NoteStatusDotsBinding {
  syncAlertOpen: boolean;
  syncAlertPopoverLeft: number;
  syncAlertPopoverRef: RefObject<HTMLDivElement | null>;
  clearSyncAlertTimers: () => void;
  scheduleSyncAlertClose: () => void;
  handleSyncAlertPrimary: (action: "open_account" | "retry_sync") => void;
  handleSyncAlertDismiss: (alertKey: string) => void;
  welcomeGuideOpen: boolean;
  welcomeGuidePopoverLeft: number;
  welcomeGuidePopoverRef: RefObject<HTMLDivElement | null>;
  clearWelcomeGuideTimers: () => void;
  scheduleWelcomeGuideClose: () => void;
  handleWelcomeGuideLogin: () => void;
  handleWelcomeGuideDismiss: () => void;
}

export interface NoteHeaderOverflowBinding extends NoteOverflowTriggerBinding {
  overflowMode: OverflowOpenMode;
  overflowPos: OverflowPopoverPosition | null;
  overflowPopoverRef: RefObject<HTMLDivElement | null>;
  handleOverflowPopoverEnter: () => void;
  handleOverflowPopoverLeave: (e: ReactPointerEvent<HTMLDivElement>) => void;
}

export interface NoteHeaderActions {
  onTabPointerDown: (e: ReactPointerEvent<HTMLElement>, tabId: string) => void;
  onSwitchTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onCreateTab: () => void;
  onDetachTab: () => void;
  onMergeAll: () => void;
  onNewNote: () => void;
  onToggleDock: () => void;
  onToggleAutoHidePause: () => void;
  onTogglePin: () => void;
  onToggleCollapse: () => void;
  onHideWindow: () => void;
}

export interface NoteHeaderProps {
  headerRef: RefObject<HTMLElement | null>;
  actionsRef: RefObject<HTMLDivElement | null>;
  noteId: string;
  noteTitle: string;
  noteColor: NoteColor;
  theme: NoteTheme;
  isMultiTab: boolean;
  totalTabsCount: number;
  topTabs: TopTabLayoutItem[];
  overflowTabs: OverflowTabItem[];
  pinned: boolean;
  collapsed: boolean;
  dockEdge: DockEdge | null;
  autoHidePaused: boolean;
  mergePreview: MergePreviewPayload | null;
  tabDrag: TabDragState | null;
  singlePlusIsTab: boolean;
  newNoteTabShortcut: string;
  newNoteShortcut: string | null;
  cheatSheetShortcut: string;
  titleEdit: NoteTitleEditBinding;
  menu: NoteHeaderMenuBinding;
  statusPopovers: NoteHeaderStatusPopoversBinding;
  overflow: NoteHeaderOverflowBinding;
  actions: NoteHeaderActions;
}

export function NoteHeader({
  headerRef,
  actionsRef,
  noteId,
  noteTitle,
  noteColor,
  theme,
  isMultiTab,
  totalTabsCount,
  topTabs,
  overflowTabs,
  pinned,
  collapsed,
  dockEdge,
  autoHidePaused,
  mergePreview,
  tabDrag,
  singlePlusIsTab,
  newNoteTabShortcut,
  newNoteShortcut,
  cheatSheetShortcut,
  titleEdit,
  menu,
  statusPopovers,
  overflow,
  actions,
}: NoteHeaderProps) {
  const { t } = useI18n();

  const btnHoverClass = theme.isDark ? "hover:bg-white/15" : "hover:bg-black/10";
  const activeBtnBg = theme.isDark ? "rgba(255, 255, 255, 0.18)" : "rgba(0, 0, 0, 0.13)";

  const redAlertDotRing = theme.isDark
    ? "0 0 0 1.5px rgba(38, 40, 44, 0.88), 0 0 0 2.5px rgba(239, 68, 68, 0.34)"
    : "0 0 0 1.5px rgba(255, 255, 255, 0.85), 0 0 0 2.5px rgba(239, 68, 68, 0.25)";
  const warmGuideDotRing = theme.isDark
    ? "0 0 0 1.5px rgba(38, 40, 44, 0.85), 0 0 0 3px rgba(232, 132, 78, 0.30)"
    : "0 0 0 1.5px rgba(255, 255, 255, 0.88), 0 0 0 3px rgba(232, 132, 78, 0.24)";

  const DockIcon =
    dockEdge === "left" ? PanelLeftClose : dockEdge === "top" ? PanelTopClose : PanelRightClose;

  const dockTooltip = dockEdge
    ? t("note.undockEdge", { edge: t(DOCK_EDGE_LABEL_KEY[dockEdge]) })
    : t("note.dockHint");

  const pauseTooltip = autoHidePaused ? t("note.resumeAutoHide") : t("note.pauseAutoHide");

  const hideTooltip = isMultiTab
    ? t("note.hideWindowCount", { count: totalTabsCount })
    : t("note.hideNote");

  const moreMenuVisualOpen = menu.menuOpen || menu.collapsedPopupKind === "more-menu";

  const headerStyle: CSSProperties = {
    backgroundColor: mergePreview?.active
      ? `color-mix(in srgb, ${theme.accent} 14%, ${theme.headerBg})`
      : theme.headerBg,
    borderBottom: isMultiTab || collapsed ? "none" : `1px solid ${theme.border}`,
    boxShadow: mergePreview?.active ? `inset 0 0 0 2px ${theme.accent}` : undefined,
  };

  const actionBtnSizeClass = isMultiTab ? "h-6 w-6" : "h-7 w-7";
  const actionBtnRevealOpenClass = isMultiTab ? "w-6 opacity-100" : "w-7 opacity-100";
  const actionBtnRevealClosedClass = isMultiTab
    ? "w-0 opacity-0 group-hover/win:w-6 group-hover/win:opacity-100"
    : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100";

  return (
    <header
      ref={headerRef}
      data-tauri-drag-region
      onDoubleClick={(e) => {
        if ((e.target as HTMLElement).closest("button, input, [data-top-tab-id]")) {
          return;
        }
        actions.onToggleCollapse();
      }}
      className={`relative flex h-10 shrink-0 items-center justify-between transition-colors ${
        isMultiTab ? `dn-tab-header pl-1.5 pr-1.5 ${collapsed ? "is-collapsed" : ""}` : "px-2"
      }`}
      style={headerStyle}
    >
      <NoteTabStrip
        isMultiTab={isMultiTab}
        totalTabsCount={totalTabsCount}
        topTabs={topTabs}
        overflowTabs={overflowTabs}
        noteTitle={noteTitle}
        theme={theme}
        btnHoverClass={btnHoverClass}
        activeBtnBg={activeBtnBg}
        redAlertDotRing={redAlertDotRing}
        warmGuideDotRing={warmGuideDotRing}
        singlePlusIsTab={singlePlusIsTab}
        newNoteTabShortcut={newNoteTabShortcut}
        newNoteShortcut={newNoteShortcut}
        collapsedPopupKind={menu.collapsedPopupKind}
        tabDrag={tabDrag}
        titleEdit={titleEdit}
        statusDots={statusPopovers}
        overflowTrigger={overflow}
        onTabPointerDown={actions.onTabPointerDown}
        onCloseTab={actions.onCloseTab}
        onCreateTab={actions.onCreateTab}
        onNewNote={actions.onNewNote}
      />

      <div
        ref={actionsRef}
        className={`relative flex shrink-0 items-center ${isMultiTab ? "gap-0" : "gap-0.5"}`}
      >
        <div
          className={`flex items-center overflow-hidden transition-all duration-150 ${
            dockEdge !== null || moreMenuVisualOpen
              ? actionBtnRevealOpenClass
              : actionBtnRevealClosedClass
          }`}
        >
          <Tooltip content={dockTooltip}>
            <button
              type="button"
              aria-label={dockTooltip}
              onClick={actions.onToggleDock}
              className={`flex ${actionBtnSizeClass} shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              style={{
                opacity: dockEdge ? 1 : undefined,
              }}
            >
              <DockIcon className="h-3.5 w-3.5" />
            </button>
          </Tooltip>
        </div>

        {dockEdge !== null && (
          <Tooltip content={pauseTooltip}>
            <button
              type="button"
              aria-label={pauseTooltip}
              onClick={actions.onToggleAutoHidePause}
              className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-80 transition hover:opacity-100 ${btnHoverClass}`}
              style={{
                opacity: autoHidePaused ? 1 : undefined,
              }}
            >
              {autoHidePaused ? (
                <Lock className="h-3.5 w-3.5" />
              ) : (
                <LockOpen className="h-3.5 w-3.5" />
              )}
            </button>
          </Tooltip>
        )}

        <div
          className={`flex items-center overflow-hidden transition-all duration-150 ${
            pinned || moreMenuVisualOpen ? actionBtnRevealOpenClass : actionBtnRevealClosedClass
          }`}
        >
          <Tooltip content={pinned ? t("common.unpinWindow") : t("common.pinWindow")}>
            <button
              type="button"
              aria-label={pinned ? t("common.unpinWindow") : t("common.pinWindow")}
              onClick={actions.onTogglePin}
              className={`flex ${actionBtnSizeClass} shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              style={{
                opacity: pinned ? 1 : undefined,
              }}
            >
              <Pin
                className="h-3.5 w-3.5"
                style={{
                  transform: pinned ? "rotate(0deg)" : "rotate(45deg)",
                }}
              />
            </button>
          </Tooltip>
        </div>

        {!isMultiTab && (
          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              collapsed || moreMenuVisualOpen
                ? "w-7 opacity-100"
                : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100"
            }`}
          >
            <Tooltip content={collapsed ? t("note.expandNote") : t("note.collapseNote")}>
              <button
                type="button"
                aria-label={collapsed ? t("note.expandNote") : t("note.collapseNote")}
                onClick={actions.onToggleCollapse}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              >
                {collapsed ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronUp className="h-4 w-4" />
                )}
              </button>
            </Tooltip>
          </div>
        )}

        <Tooltip content={t("note.moreOptions")} disabled={moreMenuVisualOpen}>
          <button
            ref={menu.moreButtonRef}
            type="button"
            aria-label={t("note.moreOptions")}
            onPointerDown={menu.onMoreButtonPointerDown}
            onClick={menu.onMoreButtonClick}
            className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
            style={{
              opacity: moreMenuVisualOpen ? 1 : undefined,
            }}
          >
            <MoreHorizontal className="h-3.5 w-3.5" />
          </button>
        </Tooltip>

        <Tooltip content={hideTooltip} align="end">
          <button
            type="button"
            aria-label={hideTooltip}
            onClick={actions.onHideWindow}
            className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
          >
            <X className="h-4 w-4" />
          </button>
        </Tooltip>

        {/* More options popover (expanded state; collapsed state uses external note-popup window) */}
        {menu.menuOpen && !collapsed && (
          <div
            ref={menu.menuPopoverRef}
            onDoubleClick={(e) => e.stopPropagation()}
            className="dn-popover-in absolute right-0 top-9 z-30 w-[214px] rounded-xl p-2 shadow-xl"
            style={{
              backgroundColor: theme.bg,
              border: `1px solid ${theme.border}`,
              color: theme.text,
            }}
          >
            <NoteMoreMenuContent
              color={noteColor}
              theme={theme}
              isMultiTab={isMultiTab}
              collapsed={collapsed}
              newNoteTabShortcut={newNoteTabShortcut}
              cheatSheetShortcut={cheatSheetShortcut}
              resetKey={`${noteId}:${menu.menuOpen}`}
              onSelectColor={menu.onSelectColor}
              onRename={menu.onRenameFromMenu}
              onNewTab={actions.onCreateTab}
              onToggleCollapse={actions.onToggleCollapse}
              onDetachTab={actions.onDetachTab}
              onMergeAll={actions.onMergeAll}
              onOpenCheatSheet={menu.onOpenCheatSheet}
              onOpenSettings={menu.onOpenSettings}
              onConfirmDelete={menu.onConfirmDelete}
            />
          </div>
        )}
      </div>

      {/* Interactive sync alert popover (expanded state; collapsed state uses external note-popup window) */}
      {statusPopovers.syncAlertOpen && statusPopovers.syncAlert && !collapsed && (
        <div
          ref={statusPopovers.syncAlertPopoverRef}
          onMouseEnter={statusPopovers.clearSyncAlertTimers}
          onMouseLeave={statusPopovers.scheduleSyncAlertClose}
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          className="dn-popover-in absolute top-10 z-40 w-[264px] max-w-[calc(100vw-16px)] rounded-xl p-2.5 shadow-xl"
          style={{
            left: `${statusPopovers.syncAlertPopoverLeft}px`,
            backgroundColor: theme.bg,
            border: `1px solid ${theme.border}`,
            color: theme.text,
          }}
        >
          <NoteSyncAlertCard
            alert={statusPopovers.syncAlert}
            theme={theme}
            descriptionClamp={3}
            onPrimaryAction={statusPopovers.handleSyncAlertPrimary}
            onDismiss={statusPopovers.handleSyncAlertDismiss}
          />
        </div>
      )}

      {/* Interactive welcome cloud guide popover (expanded state; collapsed state uses external note-popup window) */}
      {statusPopovers.welcomeGuideOpen && statusPopovers.showWelcomeGuide && !collapsed && (
        <div
          ref={statusPopovers.welcomeGuidePopoverRef}
          onMouseEnter={statusPopovers.clearWelcomeGuideTimers}
          onMouseLeave={statusPopovers.scheduleWelcomeGuideClose}
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          className="dn-popover-in absolute top-10 z-40 w-[264px] max-w-[calc(100vw-16px)] rounded-xl p-2.5 shadow-xl"
          style={{
            left: `${statusPopovers.welcomeGuidePopoverLeft}px`,
            backgroundColor: theme.bg,
            border: `1px solid ${theme.border}`,
            color: theme.text,
          }}
        >
          <NoteWelcomeGuideCard
            theme={theme}
            onLogin={statusPopovers.handleWelcomeGuideLogin}
            onDismiss={statusPopovers.handleWelcomeGuideDismiss}
          />
        </div>
      )}

      {/* Overflow tabs dropdown popover (expanded state; collapsed state uses external note-popup window) */}
      {overflow.overflowOpen && overflowTabs.length > 0 && !collapsed && (
        <NoteOverflowPopover
          overflowPopoverRef={overflow.overflowPopoverRef}
          overflowMode={overflow.overflowMode}
          overflowPos={overflow.overflowPos}
          overflowTabs={overflowTabs}
          theme={theme}
          btnHoverClass={btnHoverClass}
          newNoteTabShortcut={newNoteTabShortcut}
          onPointerEnter={overflow.handleOverflowPopoverEnter}
          onPointerLeave={overflow.handleOverflowPopoverLeave}
          onTabPointerDown={actions.onTabPointerDown}
          onSwitchTab={actions.onSwitchTab}
          onCloseTab={actions.onCloseTab}
          onCreateTab={actions.onCreateTab}
        />
      )}
    </header>
  );
}
