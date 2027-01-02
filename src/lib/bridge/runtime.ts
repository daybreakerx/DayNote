import type { DockHideMode, DockStatePayload, Note, TabSummary } from "../../types/note";
import type { ShortcutConfig } from "../../types/settings";

export interface WindowBootstrapPayload {
  windowLabel: string;
  groupId: string | null;
  note: Note;
  tabs: TabSummary[];
  pinned: boolean;
  collapsed: boolean;
  dockState: DockStatePayload;
  autoFocusTitle?: boolean;
  shortcuts?: ShortcutConfig;
  dockHideMode?: DockHideMode;
  dockStripWidth?: number;
  dockPeekWidth?: number;
  dockHandleLength?: number;
  noteFontSize?: number;
}

declare global {
  interface Window {
    __DAYNOTE_BOOTSTRAP__?: WindowBootstrapPayload | null;
  }
}

export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface InsertMarkdownPayload {
  prefix: string;
  suffix?: string | null;
  placeholder?: string | null;
  block: boolean;
}

export interface CheatSheetTarget {
  windowLabel: string;
  noteId: string;
  title: string;
}

export interface NativeTooltipPayload {
  tooltipId: string;
  content: string;
  shortcut?: string;
  anchorX: number;
  anchorWidth: number;
  windowHeight: number;
  align: "start" | "center" | "end";
  preferredSide: "top" | "bottom" | "left" | "right";
}

export const DOCK_STATE_EVENT = "daynote://dock-state";
export const WINDOW_TABS_CHANGED_EVENT = "daynote://window-tabs-changed";
export const WINDOW_CLOSE_FLUSH_EVENT = "daynote://window-close-flush";
export const MERGE_PREVIEW_EVENT = "daynote://merge-preview";
export const SETTINGS_CHANGED_EVENT = "daynote://settings-changed";
export const NOTE_UPDATED_EVENT = "daynote://note-updated";
export const TRAY_REFRESH_EVENT = "daynote://tray-refresh";
export const TRAY_PREVIEW_EVENT = "daynote://tray-preview";
export const INSERT_MARKDOWN_EVENT = "daynote://insert-markdown";
export const CHEATSHEET_TARGET_CHANGED_EVENT = "daynote://cheatsheet-target-changed";

const MAX_IMAGE_DATA_URL_CACHE_ENTRIES = 64;
const imageDataUrlCache = new Map<string, string>();

export function setImageDataUrlCache(key: string, dataUrl: string): void {
  if (imageDataUrlCache.has(key)) {
    imageDataUrlCache.delete(key);
  }
  imageDataUrlCache.set(key, dataUrl);
  while (imageDataUrlCache.size > MAX_IMAGE_DATA_URL_CACHE_ENTRIES) {
    const oldestKey = imageDataUrlCache.keys().next().value;
    if (oldestKey === undefined) break;
    imageDataUrlCache.delete(oldestKey);
  }
}

export function getImageDataUrlCache(key: string): string | undefined {
  const value = imageDataUrlCache.get(key);
  if (value !== undefined) {
    imageDataUrlCache.delete(key);
    imageDataUrlCache.set(key, value);
  }
  return value;
}

export function deleteImageDataUrlCache(key: string): void {
  imageDataUrlCache.delete(key);
}

export function clearImageDataUrlCache(): void {
  imageDataUrlCache.clear();
}
