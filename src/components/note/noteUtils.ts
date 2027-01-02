import type { CSSProperties } from "react";
import { isTauriRuntime } from "../../lib/bridge";
import type {
  DockEdge,
  DockHideMode,
  DockVisualState,
  Note,
  NoteTheme,
  TabSummary,
} from "../../types/note";

export interface DockHandleMetrics {
  offset?: number;
  length: number;
  thickness: number;
}

export interface TabDragState {
  draggedId: string;
  started: boolean;
  detachReady: boolean;
  dropTargetId: string | null;
  dropSide: "before" | "after" | null;
}

export const DOCK_EDGE_LABEL_KEY = {
  left: "dock.edge.left",
  right: "dock.edge.right",
  top: "dock.edge.top",
} as const;

export const TAB_DRAG_THRESHOLD_PX = 6;
export const TAB_DETACH_OUTSIDE_MARGIN_PX = 24;

export function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function fireAndForget(result: unknown): void {
  void Promise.resolve(result).catch(() => {});
}

export function toDefaultTabs(note: Note): TabSummary[] {
  return [
    {
      id: note.meta.id,
      title: note.meta.title,
      color: note.meta.color,
    },
  ];
}

export function buildNoteThemeVars(
  theme: NoteTheme,
  noteFontSize: number,
  borderless: boolean
): CSSProperties {
  return {
    backgroundColor: theme.bg,
    color: theme.text,
    border: borderless ? "none" : `1px solid ${theme.border}`,
    "--dn-bg": theme.bg,
    "--dn-border": theme.border,
    "--dn-text": theme.text,
    "--dn-muted": theme.muted,
    "--dn-code-bg": theme.isDark ? "rgba(255, 255, 255, 0.12)" : "rgba(0, 0, 0, 0.08)",
    "--dn-quote-border": theme.isDark ? "rgba(255, 255, 255, 0.28)" : "rgba(0, 0, 0, 0.22)",
    "--dn-scrollbar": theme.isDark ? "rgba(255, 255, 255, 0.22)" : "rgba(0, 0, 0, 0.16)",
    "--dn-accent": theme.accent,
    "--dn-font-size": `${noteFontSize}px`,
    "--dn-highlight-bg": theme.isDark ? "rgba(250, 204, 21, 0.28)" : "rgba(250, 204, 21, 0.44)",
  } as CSSProperties;
}

export function computeDockOverlayVisibility(
  dockEdge: DockEdge | null,
  dockVisualState: DockVisualState,
  dockHideMode: DockHideMode
) {
  const isDockedHidden = dockVisualState === "hidden" && dockEdge !== null;
  const showStripDockOverlay = isDockedHidden && dockHideMode === "strip";
  const isWindowsNativeDockHandle =
    isTauriRuntime() && typeof navigator !== "undefined" && /Win/i.test(navigator.userAgent);
  const showWebDockHandleOverlay =
    isDockedHidden && dockHideMode === "tag" && !isWindowsNativeDockHandle;
  return { showStripDockOverlay, showWebDockHandleOverlay };
}
