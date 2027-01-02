import { ChevronDown, Plus, X } from "lucide-react";
import {
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useRef,
} from "react";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import { useI18n } from "../../lib/i18n";
import type { StickySyncAlert } from "../../lib/syncAlert";
import type { OverflowTabItem, TopTabLayoutItem } from "../../lib/tabLayout";
import { NOTE_THEMES, type NoteTheme } from "../../types/note";
import { formatShortcutLabel } from "../../types/settings";
import { Tooltip } from "../ui/Tooltip";
import type { TabDragState } from "./noteUtils";

export interface NoteTitleEditBinding {
  editingTitle: boolean;
  titleDraft: string;
  titleInputRef: RefObject<HTMLInputElement | null>;
  handleTitleDraftChange: (value: string) => void;
  commitTitleEdit: () => Promise<void>;
  handleTitleKeyDown: (event: ReactKeyboardEvent<HTMLInputElement>) => void;
  beginTitleEdit: () => void;
  handleTitleMouseDown: (event: ReactMouseEvent<HTMLButtonElement>) => void;
}

export interface NoteStatusDotsBinding {
  syncAlert: StickySyncAlert | null;
  showWelcomeGuide: boolean;
  normalSyncTooltip: string | null;
  syncAlertDotRef: RefObject<HTMLButtonElement | null>;
  handleSyncAlertDotPointerDown: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleSyncAlertDotEnter: () => void;
  handleSyncAlertDotLeave: () => void;
  handleSyncAlertDotClick: (e: ReactMouseEvent<HTMLButtonElement>) => void;
  welcomeGuideDotRef: RefObject<HTMLButtonElement | null>;
  handleWelcomeGuideDotPointerDown: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleWelcomeGuideDotEnter: () => void;
  handleWelcomeGuideDotLeave: () => void;
  handleWelcomeGuideDotClick: (e: ReactMouseEvent<HTMLButtonElement>) => void;
}

export interface NoteOverflowTriggerBinding {
  overflowOpen: boolean;
  overflowButtonRef: RefObject<HTMLButtonElement | null>;
  handleOverflowButtonPointerDown: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleOverflowPointerEnter: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleOverflowPointerMove: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleOverflowPointerLeave: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  handleOverflowButtonClick: () => void;
}

export interface NoteTabStripProps {
  isMultiTab: boolean;
  totalTabsCount: number;
  topTabs: TopTabLayoutItem[];
  overflowTabs: OverflowTabItem[];
  noteTitle: string;
  theme: NoteTheme;
  btnHoverClass: string;
  activeBtnBg: string;
  redAlertDotRing: string;
  warmGuideDotRing: string;
  singlePlusIsTab: boolean;
  newNoteTabShortcut: string;
  newNoteShortcut: string | null;
  collapsedPopupKind: NotePopupKind | null;
  tabDrag: TabDragState | null;
  titleEdit: NoteTitleEditBinding;
  statusDots: NoteStatusDotsBinding;
  overflowTrigger: NoteOverflowTriggerBinding;
  onTabPointerDown: (e: ReactPointerEvent<HTMLElement>, tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onCreateTab: () => void;
  onNewNote: () => void;
}

export function NoteTabStrip({
  isMultiTab,
  totalTabsCount,
  topTabs,
  overflowTabs,
  noteTitle,
  theme,
  btnHoverClass,
  activeBtnBg,
  redAlertDotRing,
  warmGuideDotRing,
  singlePlusIsTab,
  newNoteTabShortcut,
  newNoteShortcut,
  collapsedPopupKind,
  tabDrag,
  titleEdit,
  statusDots,
  overflowTrigger,
  onTabPointerDown,
  onCloseTab,
  onCreateTab,
  onNewNote,
}: NoteTabStripProps) {
  const { t } = useI18n();
  const titleSpanRefs = useRef<Map<string, HTMLSpanElement>>(new Map());
  const { editingTitle } = titleEdit;

  if (isMultiTab) {
    const overflowVisualOpen =
      overflowTrigger.overflowOpen || collapsedPopupKind === "overflow-tabs";

    return (
      <div
        data-tauri-drag-region
        role="tablist"
        aria-label={t("note.tabsAria")}
        className="flex min-w-0 flex-1 items-end gap-1 self-stretch overflow-x-clip pl-1.5 pr-1"
      >
        {topTabs.map((item) => {
          const { tab, isActive, slotNumber, width, minWidth } = item;
          const tabTheme = NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow;
          const isDraggingThis = tabDrag?.started && tabDrag.draggedId === tab.id;
          const showDropIndicator =
            tabDrag?.started &&
            !tabDrag.detachReady &&
            tabDrag.dropTargetId === tab.id &&
            tabDrag.dropSide !== null;

          return (
            <div
              key={tab.id}
              role="tab"
              tabIndex={isActive ? 0 : -1}
              aria-selected={isActive}
              data-top-tab-id={tab.id}
              onPointerDown={(e) => onTabPointerDown(e, tab.id)}
              onDoubleClick={(e) => {
                e.stopPropagation();
                if (isActive && !editingTitle) {
                  titleEdit.beginTitleEdit();
                }
              }}
              className={`group/tab relative mt-[5px] flex h-[35px] cursor-default items-center gap-[5px] self-end pl-[9px] pr-[5px] pb-[2px] text-xs transition-colors ${
                isActive
                  ? "dn-tab-active font-semibold"
                  : `rounded-t-[7px] font-normal ${
                      theme.isDark ? "hover:bg-white/[0.09]" : "hover:bg-black/[0.055]"
                    }`
              }`}
              style={{
                color: isActive ? theme.text : theme.muted,
                opacity: isDraggingThis ? 0.45 : undefined,
                width: `${width}px`,
                flex: `0 1 ${width}px`,
                minWidth: `${Math.min(width, minWidth)}px`,
              }}
            >
              {showDropIndicator && (
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute top-1 bottom-1 z-10 w-[2px] rounded-full"
                  style={{
                    backgroundColor: theme.accent,
                    left: tabDrag.dropSide === "before" ? "-3px" : undefined,
                    right: tabDrag.dropSide === "after" ? "-3px" : undefined,
                  }}
                />
              )}

              <div className="flex min-w-0 flex-1 items-center gap-[5px] overflow-hidden">
                {isActive && statusDots.syncAlert ? (
                  <button
                    ref={statusDots.syncAlertDotRef}
                    type="button"
                    aria-label={t("note.syncAlert.aria")}
                    onPointerDown={statusDots.handleSyncAlertDotPointerDown}
                    onDoubleClick={(e) => e.stopPropagation()}
                    onMouseEnter={statusDots.handleSyncAlertDotEnter}
                    onMouseLeave={statusDots.handleSyncAlertDotLeave}
                    onClick={statusDots.handleSyncAlertDotClick}
                    className="grid h-4 w-4 shrink-0 place-items-center rounded-full transition hover:scale-110"
                  >
                    <span
                      className="h-2 w-2 rounded-full"
                      style={{
                        backgroundColor: "#EF4444",
                        boxShadow: redAlertDotRing,
                      }}
                    />
                  </button>
                ) : isActive && statusDots.showWelcomeGuide ? (
                  <button
                    ref={statusDots.welcomeGuideDotRef}
                    type="button"
                    aria-label={t("note.welcomeGuide.aria")}
                    onPointerDown={statusDots.handleWelcomeGuideDotPointerDown}
                    onDoubleClick={(e) => e.stopPropagation()}
                    onMouseEnter={statusDots.handleWelcomeGuideDotEnter}
                    onMouseLeave={statusDots.handleWelcomeGuideDotLeave}
                    onClick={statusDots.handleWelcomeGuideDotClick}
                    className="grid h-4 w-4 shrink-0 place-items-center rounded-full transition hover:scale-110"
                  >
                    <span
                      className="h-2 w-2 rounded-full"
                      style={{
                        backgroundColor: "#E8844E",
                        boxShadow: warmGuideDotRing,
                        animation: "daynote-guide-pulse 2.8s ease-in-out infinite",
                      }}
                    />
                  </button>
                ) : isActive && statusDots.normalSyncTooltip ? (
                  <Tooltip
                    content={statusDots.normalSyncTooltip}
                    align="start"
                    disabled={Boolean(tabDrag?.started)}
                  >
                    <span
                      className="h-2 w-2 shrink-0 rounded-full"
                      style={{
                        backgroundColor: tabTheme.swatch,
                        boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                      }}
                    />
                  </Tooltip>
                ) : (
                  <span
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{
                      backgroundColor: tabTheme.swatch,
                      boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                    }}
                  />
                )}

                {isActive && editingTitle ? (
                  <input
                    ref={titleEdit.titleInputRef}
                    type="text"
                    value={titleEdit.titleDraft}
                    onChange={(e) => titleEdit.handleTitleDraftChange(e.target.value)}
                    onBlur={() => void titleEdit.commitTitleEdit()}
                    onKeyDown={titleEdit.handleTitleKeyDown}
                    onPointerDown={(e) => e.stopPropagation()}
                    onMouseDown={(e) => e.stopPropagation()}
                    onDoubleClick={(e) => e.stopPropagation()}
                    aria-label={t("note.titleAria")}
                    className="h-5 min-w-0 flex-1 rounded border px-1 text-xs font-medium outline-none"
                    style={{
                      backgroundColor: theme.isDark
                        ? "rgba(255, 255, 255, 0.12)"
                        : "rgba(255, 255, 255, 0.72)",
                      borderColor: theme.accent,
                      color: theme.text,
                    }}
                  />
                ) : (
                  <Tooltip
                    content={tab.title}
                    side="bottom"
                    delayMs={320}
                    disabled={editingTitle || Boolean(tabDrag?.started)}
                    shortcut={
                      slotNumber <= 9 ? formatShortcutLabel(`CmdOrCtrl+${slotNumber}`) : undefined
                    }
                    shrinkable
                    canOpen={() => {
                      const el = titleSpanRefs.current.get(tab.id);
                      return Boolean(el && el.scrollWidth > el.clientWidth + 1);
                    }}
                  >
                    <span
                      ref={(el) => {
                        if (el) {
                          titleSpanRefs.current.set(tab.id, el);
                        } else {
                          titleSpanRefs.current.delete(tab.id);
                        }
                      }}
                      className="min-w-0 flex-1 truncate"
                    >
                      {tab.title}
                    </span>
                  </Tooltip>
                )}

                {!(isActive && editingTitle) && (
                  <Tooltip
                    content={t("note.hideThisNote")}
                    shortcut={isActive ? formatShortcutLabel("CmdOrCtrl+W") || "Ctrl+W" : undefined}
                  >
                    <button
                      type="button"
                      aria-label={t("note.hideTabAria", { title: tab.title })}
                      data-tab-close="true"
                      onPointerDown={(e) => e.stopPropagation()}
                      onDoubleClick={(e) => e.stopPropagation()}
                      onClick={(e) => {
                        e.stopPropagation();
                        onCloseTab(tab.id);
                      }}
                      className={`grid h-[18px] shrink-0 place-items-center overflow-hidden rounded-[5px] transition-all duration-120 ${
                        isActive
                          ? "w-[18px] opacity-55 hover:opacity-100"
                          : "w-0 opacity-0 group-hover/tab:w-[18px] group-hover/tab:opacity-55 hover:!opacity-100"
                      } ${btnHoverClass}`}
                    >
                      <X className="h-[11px] w-[11px] stroke-[2.2]" />
                    </button>
                  </Tooltip>
                )}
              </div>
            </div>
          );
        })}

        {overflowTabs.length > 0 && (
          <button
            ref={overflowTrigger.overflowButtonRef}
            type="button"
            aria-label={t("note.moreTabsCount", { count: totalTabsCount })}
            aria-expanded={overflowVisualOpen}
            onPointerDown={overflowTrigger.handleOverflowButtonPointerDown}
            onDoubleClick={(e) => e.stopPropagation()}
            onPointerEnter={overflowTrigger.handleOverflowPointerEnter}
            onPointerMove={overflowTrigger.handleOverflowPointerMove}
            onPointerLeave={overflowTrigger.handleOverflowPointerLeave}
            onClick={overflowTrigger.handleOverflowButtonClick}
            className={`inline-flex h-6 shrink-0 items-center gap-[3px] self-center rounded-[7px] pl-[7px] pr-[6px] font-mono text-[11px] font-semibold transition-colors ${
              overflowVisualOpen
                ? ""
                : theme.isDark
                  ? "bg-white/[0.09] hover:bg-white/[0.15]"
                  : "bg-black/[0.055] hover:bg-black/[0.09]"
            }`}
            style={{
              backgroundColor: overflowVisualOpen ? activeBtnBg : undefined,
              color: overflowVisualOpen ? theme.text : theme.muted,
            }}
          >
            <span>+{overflowTabs.length}</span>
            <ChevronDown className="h-3 w-3 stroke-[2.2]" />
          </button>
        )}

        {overflowTabs.length === 0 && (
          <Tooltip
            content={t("note.newTab")}
            shortcut={newNoteTabShortcut}
            wrapperClassName="self-center"
          >
            <button
              type="button"
              aria-label={t("note.newTab")}
              onPointerDown={(e) => e.stopPropagation()}
              onDoubleClick={(e) => e.stopPropagation()}
              onClick={onCreateTab}
              className={`flex h-6 w-6 shrink-0 items-center justify-center self-center rounded-[7px] opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
            >
              <Plus className="h-3.5 w-3.5" />
            </button>
          </Tooltip>
        )}

        <div data-tauri-drag-region className="min-w-[6px] flex-1 self-stretch" />
      </div>
    );
  }

  return (
    <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-1 pr-2">
      <Tooltip
        content={singlePlusIsTab ? t("note.newTab") : t("note.newNote")}
        shortcut={singlePlusIsTab ? newNoteTabShortcut : formatShortcutLabel(newNoteShortcut)}
        align="start"
      >
        <button
          type="button"
          aria-label={singlePlusIsTab ? t("note.newTab") : t("note.newNote")}
          onClick={onNewNote}
          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition ${btnHoverClass}`}
        >
          <Plus className="h-4 w-4" />
        </button>
      </Tooltip>

      {statusDots.syncAlert && (
        <button
          ref={statusDots.syncAlertDotRef}
          type="button"
          aria-label={t("note.syncAlert.aria")}
          onPointerDown={statusDots.handleSyncAlertDotPointerDown}
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          onMouseEnter={statusDots.handleSyncAlertDotEnter}
          onMouseLeave={statusDots.handleSyncAlertDotLeave}
          onClick={statusDots.handleSyncAlertDotClick}
          className="grid h-5 w-5 shrink-0 place-items-center rounded-full transition hover:scale-110"
        >
          <span
            className="h-2 w-2 rounded-full"
            style={{
              backgroundColor: "#EF4444",
              boxShadow: redAlertDotRing,
            }}
          />
        </button>
      )}

      {!statusDots.syncAlert && statusDots.showWelcomeGuide && (
        <button
          ref={statusDots.welcomeGuideDotRef}
          type="button"
          aria-label={t("note.welcomeGuide.aria")}
          onPointerDown={statusDots.handleWelcomeGuideDotPointerDown}
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          onMouseEnter={statusDots.handleWelcomeGuideDotEnter}
          onMouseLeave={statusDots.handleWelcomeGuideDotLeave}
          onClick={statusDots.handleWelcomeGuideDotClick}
          className="grid h-5 w-5 shrink-0 place-items-center rounded-full transition hover:scale-110"
        >
          <span
            className="h-2 w-2 rounded-full"
            style={{
              backgroundColor: "#E8844E",
              boxShadow: warmGuideDotRing,
              animation: "daynote-guide-pulse 2.8s ease-in-out infinite",
            }}
          />
        </button>
      )}

      {editingTitle ? (
        <input
          ref={titleEdit.titleInputRef}
          type="text"
          value={titleEdit.titleDraft}
          onChange={(e) => titleEdit.handleTitleDraftChange(e.target.value)}
          onBlur={() => void titleEdit.commitTitleEdit()}
          onKeyDown={titleEdit.handleTitleKeyDown}
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          aria-label={t("note.titleAria")}
          className="h-6 min-w-0 max-w-[180px] flex-1 rounded-md border px-1.5 text-xs font-medium outline-none"
          style={{
            backgroundColor: theme.isDark
              ? "rgba(255, 255, 255, 0.12)"
              : "rgba(255, 255, 255, 0.62)",
            borderColor: theme.accent,
            color: theme.text,
          }}
        />
      ) : (
        <div
          data-tauri-drag-region
          className="flex min-w-0 flex-1 items-center [&>span]:min-w-0 [&>span]:max-w-full [&>span]:shrink"
        >
          <Tooltip
            content={t("note.doubleClickRename")}
            shortcut="F2"
            align="start"
            disabled={editingTitle}
          >
            <button
              type="button"
              aria-label={t("note.doubleClickRename")}
              onDoubleClick={(e) => {
                e.stopPropagation();
                titleEdit.beginTitleEdit();
              }}
              onMouseDown={titleEdit.handleTitleMouseDown}
              className={`inline-flex max-w-full min-w-0 cursor-default items-center rounded-md px-1.5 py-0.5 text-left text-xs font-medium transition ${
                theme.isDark ? "hover:bg-white/12" : "hover:bg-black/8"
              }`}
              style={{ color: theme.text }}
            >
              <span className="block truncate text-xs font-medium">{noteTitle}</span>
            </button>
          </Tooltip>
        </div>
      )}
    </div>
  );
}
