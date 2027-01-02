import { Plus, X } from "lucide-react";
import type { PointerEvent as ReactPointerEvent, RefObject } from "react";
import type { OverflowOpenMode } from "../../lib/hoverIntent";
import { useI18n } from "../../lib/i18n";
import type { OverflowTabItem } from "../../lib/tabLayout";
import { NOTE_THEMES, type NoteTheme } from "../../types/note";
import { formatShortcutLabel } from "../../types/settings";
import { Tooltip } from "../ui/Tooltip";
import type { OverflowPopoverPosition } from "./useNoteOverflow";

export interface NoteOverflowPopoverProps {
  overflowPopoverRef: RefObject<HTMLDivElement | null>;
  overflowMode: OverflowOpenMode;
  overflowPos: OverflowPopoverPosition | null;
  overflowTabs: OverflowTabItem[];
  theme: NoteTheme;
  btnHoverClass: string;
  newNoteTabShortcut: string;
  onPointerEnter: () => void;
  onPointerLeave: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onTabPointerDown: (event: ReactPointerEvent<HTMLElement>, tabId: string) => void;
  onSwitchTab: (tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onCreateTab: () => void;
}

export function NoteOverflowPopover({
  overflowPopoverRef,
  overflowMode,
  overflowPos,
  overflowTabs,
  theme,
  btnHoverClass,
  newNoteTabShortcut,
  onPointerEnter,
  onPointerLeave,
  onTabPointerDown,
  onSwitchTab,
  onCloseTab,
  onCreateTab,
}: NoteOverflowPopoverProps) {
  const { t } = useI18n();

  return (
    <div
      ref={overflowPopoverRef}
      onDoubleClick={(e) => e.stopPropagation()}
      onMouseDown={(e) => e.stopPropagation()}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
      className="dn-popover-in absolute top-10 z-30 w-[216px] max-w-[calc(100vw-16px)] rounded-xl p-1.5 shadow-xl"
      style={{
        left: `${overflowPos?.left ?? 8}px`,
        backgroundColor: theme.bg,
        border: `1px solid ${theme.border}`,
        color: theme.text,
      }}
    >
      {overflowMode === "hover" && overflowPos && overflowPos.bridgeWidth > 0 && (
        <div
          aria-hidden="true"
          className="pointer-events-auto absolute"
          style={{
            top: "-10px",
            height: "10px",
            left: `${overflowPos.bridgeLeft}px`,
            width: `${overflowPos.bridgeWidth}px`,
          }}
        />
      )}
      <div
        className="flex items-center justify-between px-2 pb-1.5 pt-1 text-[10.5px] font-semibold"
        style={{ color: theme.muted }}
      >
        <span>{t("note.overflowTabsTitle", { count: overflowTabs.length })}</span>
        <span className="font-normal opacity-75">{t("note.clickToSwitch")}</span>
      </div>
      <div
        className={`max-h-[220px] overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full ${
          theme.isDark
            ? "[&::-webkit-scrollbar-thumb]:bg-white/[0.22] hover:[&::-webkit-scrollbar-thumb]:bg-white/[0.32]"
            : "[&::-webkit-scrollbar-thumb]:bg-black/[0.16] hover:[&::-webkit-scrollbar-thumb]:bg-black/[0.26]"
        }`}
      >
        {overflowTabs.map(({ tab, slotNumber }) => {
          const tabTheme = NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow;
          const shortcutHint =
            slotNumber <= 9 ? formatShortcutLabel(`CmdOrCtrl+${slotNumber}`) : "";

          return (
            <div
              key={tab.id}
              role="button"
              tabIndex={0}
              onPointerDown={(e) => onTabPointerDown(e, tab.id)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  onSwitchTab(tab.id);
                }
              }}
              className={`group/dd flex h-[30px] cursor-default items-center gap-2 rounded-[7px] pl-2 pr-1.5 text-xs transition-colors ${
                theme.isDark ? "hover:bg-white/[0.09]" : "hover:bg-black/[0.055]"
              }`}
            >
              <span
                className="h-2 w-2 shrink-0 rounded-full"
                style={{
                  backgroundColor: tabTheme.swatch,
                  boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                }}
              />
              <span className="min-w-0 flex-1 truncate">{tab.title}</span>
              {shortcutHint && (
                <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
                  {shortcutHint}
                </kbd>
              )}
              <Tooltip content={t("note.hideThisNote")} side="left">
                <button
                  type="button"
                  aria-label={t("note.hideTabAria", { title: tab.title })}
                  data-tab-close="true"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation();
                    onCloseTab(tab.id);
                  }}
                  className={`grid h-5 w-5 shrink-0 place-items-center rounded-[5px] opacity-0 transition group-hover/dd:opacity-70 hover:!opacity-100 ${btnHoverClass}`}
                  style={{ color: theme.muted }}
                >
                  <X className="h-[11px] w-[11px] stroke-[2.2]" />
                </button>
              </Tooltip>
            </div>
          );
        })}
      </div>
      <div className="my-1.5 h-px" style={{ backgroundColor: theme.border }} />
      <button
        type="button"
        onClick={onCreateTab}
        className={`flex h-[30px] w-full items-center justify-between gap-2 rounded-[7px] px-2 text-left text-xs font-medium transition ${
          theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
        }`}
        style={{ color: theme.text }}
      >
        <span className="flex min-w-0 items-center gap-2">
          <Plus className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{t("note.newTab")}</span>
        </span>
        <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
          {newNoteTabShortcut}
        </kbd>
      </button>
    </div>
  );
}
