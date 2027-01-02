import { useI18n } from "../../lib/i18n";
import {
  type DockEdge,
  type MergePreviewPayload,
  NOTE_THEMES,
  type NoteTheme,
  type TabSummary,
} from "../../types/note";
import type { DockHandleMetrics, TabDragState } from "./noteUtils";

export interface NoteStatusBannersProps {
  mergePreview: MergePreviewPayload | null;
  tabDrag: TabDragState | null;
  collapsed: boolean;
  theme: NoteTheme;
  titleError: string | null;
  unsavedError?: string;
}

export function NoteStatusBanners({
  mergePreview,
  tabDrag,
  collapsed,
  theme,
  titleError,
  unsavedError,
}: NoteStatusBannersProps) {
  const { t } = useI18n();

  return (
    <>
      {/* Merge preview floating pill */}
      {mergePreview?.active && (
        <div
          role="status"
          aria-live="polite"
          className="dn-popover-in pointer-events-none absolute left-1/2 z-40 -translate-x-1/2 rounded-full px-3 py-1 text-[11px] font-semibold whitespace-nowrap text-white shadow-lg"
          style={{
            top: collapsed ? "6px" : "44px",
            backgroundColor: theme.accent,
          }}
        >
          {t("note.dropToMerge", { count: mergePreview.incomingCount })}
        </div>
      )}

      {/* Drag-out detach floating banner */}
      {tabDrag?.started && tabDrag.detachReady && (
        <div
          role="status"
          aria-live="polite"
          className="dn-popover-in pointer-events-none absolute left-1/2 z-40 -translate-x-1/2 rounded-full px-3 py-1 text-[11px] font-semibold whitespace-nowrap text-white shadow-lg"
          style={{
            top: collapsed ? "6px" : "44px",
            backgroundColor: theme.accent,
          }}
        >
          {t("note.dropToDetach")}
        </div>
      )}

      {(titleError || unsavedError) && (
        <div
          role="alert"
          className="absolute left-2 right-2 top-10 z-40 flex items-start gap-1.5 rounded-md border border-red-300 bg-red-50/95 px-2.5 py-1 text-[11px] font-medium text-red-600 shadow-md"
          style={{
            animation: "daynote-title-error-in 140ms ease-out",
          }}
        >
          {unsavedError && (
            <span className="mt-[1px] shrink-0 rounded bg-red-600 px-1 py-0.5 text-[10px] font-semibold leading-none text-white">
              {t("note.unsavedBadge")}
            </span>
          )}
          <span className="min-w-0 flex-1 break-words leading-snug">
            {titleError ?? unsavedError}
          </span>
        </div>
      )}
    </>
  );
}

export interface NoteDockHiddenOverlaysProps {
  showStripDockOverlay: boolean;
  showWebDockHandleOverlay: boolean;
  dockEdge: DockEdge | null;
  dockHandleMetrics: DockHandleMetrics | null;
  dockPeekWidth: number;
  dockHandleLength: number;
  tabs: TabSummary[];
  theme: NoteTheme;
}

export function NoteDockHiddenOverlays({
  showStripDockOverlay,
  showWebDockHandleOverlay,
  dockEdge,
  dockHandleMetrics,
  dockPeekWidth,
  dockHandleLength,
  tabs,
  theme,
}: NoteDockHiddenOverlaysProps) {
  const tagThickness = dockHandleMetrics?.thickness ?? dockPeekWidth;
  const tagLength = dockHandleMetrics?.length ?? dockHandleLength;
  const tagOffset = dockHandleMetrics?.offset;
  const tagRadius = Math.min(6, Math.max(2, tagThickness));

  const dockHandleGradient = (() => {
    if (!showWebDockHandleOverlay || tabs.length < 2) return undefined;
    const angle = dockEdge === "top" ? "90deg" : "180deg";
    const step = 100 / tabs.length;
    const stops = tabs
      .map((tab, idx) => {
        const edgeColor = (NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow).headerBg;
        const start = +(idx * step).toFixed(2);
        const end = +((idx + 1) * step).toFixed(2);
        return `${edgeColor} ${start}% ${end}%`;
      })
      .join(", ");
    return `linear-gradient(${angle}, ${stops})`;
  })();

  return (
    <>
      {/* Classic full-edge peek strip overlay when docked and hidden in strip mode */}
      {showStripDockOverlay && (
        <div
          aria-hidden="true"
          data-dock-handle="strip"
          className="pointer-events-none absolute inset-0 z-40"
          style={{
            backgroundColor: theme.headerBg,
          }}
        />
      )}

      {/* Bookmark-tag overlay for non-Windows / browser preview when docked and hidden (Windows uses a native layered popup handle) */}
      {showWebDockHandleOverlay && (
        <div
          aria-hidden="true"
          data-dock-handle="tag"
          onMouseDown={(e) => e.preventDefault()}
          className="pointer-events-auto absolute inset-0 z-40 cursor-pointer"
          style={{
            backgroundColor: theme.bg,
          }}
        >
          {dockEdge === "left" && (
            <div
              className="absolute right-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform: tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderTop: `1px solid ${theme.border}`,
                borderRight: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderTopRightRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
          {dockEdge === "right" && (
            <div
              className="absolute left-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform: tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderTop: `1px solid ${theme.border}`,
                borderLeft: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderTopLeftRadius: `${tagRadius}px`,
                borderBottomLeftRadius: `${tagRadius}px`,
              }}
            />
          )}
          {dockEdge === "top" && (
            <div
              className="absolute bottom-0"
              style={{
                height: `${tagThickness}px`,
                width: `${tagLength}px`,
                left: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform: tagOffset !== undefined ? undefined : "translateX(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderLeft: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderRight: `1px solid ${theme.border}`,
                borderBottomLeftRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
        </div>
      )}
    </>
  );
}
