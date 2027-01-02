import type { DockHideMode } from "./note";

export type { DockHideMode } from "./note";

export type ShortcutAction = "newNote" | "showAll" | "hideAll" | "cheatSheet";

export interface ShortcutConfig {
  newNote: string | null;
  showAll: string | null;
  hideAll: string | null;
  cheatSheet: string | null;
}

export interface ShortcutRegistrationStatus {
  newNoteConflict: string | null;
  showAllConflict: string | null;
  hideAllConflict: string | null;
  cheatSheetConflict: string | null;
}

export type AutostartMode = "registry" | "msix" | "unsupported";

export type NewNoteMode = "window" | "tab";

export type AppLanguage = "system" | "zh-CN" | "en";

export type ResolvedLocale = "zh-CN" | "en";

export interface SettingsSnapshot {
  notesDir: string;
  defaultNotesDir: string;
  isCustomNotesDir: boolean;
  envOverrideDir: string | null;
  autostartEnabled: boolean;
  autostartSupported: boolean;
  autostartMode: AutostartMode;
  autostartNote: string | null;
  shortcuts: ShortcutConfig;
  shortcutStatus: ShortcutRegistrationStatus;
  dockHideMode: DockHideMode;
  dockStripWidth: number;
  dockPeekWidth: number;
  dockHandleLength: number;
  defaultNoteColor: import("./note").NoteColor;
  newNoteMode: NewNoteMode;
  documentContentWidth: number;
  noteFontSize: number;
  documentFontSize: number;
  language: AppLanguage;
  resolvedLanguage: ResolvedLocale;
  autoCheckUpdates: boolean;
  autoDownloadUpdates: boolean;
  receiveBetaUpdates?: boolean;
  notifiedUpdateVersion: string | null;
  skippedUpdateVersion: string | null;
  welcomeCloudGuideDismissed?: boolean;
  telemetryEnabled?: boolean;
  corruptSettingsNotice?: string | null;
}

export type DirectorySwitchMode = "migrate" | "switchOnly";

export interface ShortcutCheckResult {
  available: boolean;
  conflictReason: string | null;
}

export interface UnreadableFile {
  fileName: string;
  reason: string;
}

export interface UnreferencedAsset {
  fileName: string;
  relPath: string;
  sizeBytes: number;
  modifiedAt: string;
}

export interface UnreferencedAssetsScan {
  items: UnreferencedAsset[];
  totalBytes: number;
  scannedMarkdownCount: number;
  skippedRecentCount: number;
}

export interface TrashAssetsResult {
  deletedCount: number;
  freedBytes: number;
  failed: string[];
}

export interface MarkdownFileAssocStatus {
  supported: boolean;
  isDefault: boolean;
  currentHandler: string | null;
  canSetDirectly: boolean;
  deepLinkSupported: boolean;
}

export interface SetDefaultMarkdownResult {
  status: MarkdownFileAssocStatus;
  openedSystemSettings: boolean;
}

export type FeedbackCategory = "bug" | "feature" | "other";

export interface FeedbackContextPayload {
  appVersion: string;
  platform: string;
  osVersion: string;
  installChannel: string;
  locale: string;
  receiveBetaUpdates: boolean;
  hasCrashLog: boolean;
  crashLogExcerpt: string | null;
  defaultContact: string | null;
}

export interface SubmitFeedbackInput {
  category: FeedbackCategory;
  content: string;
  contact?: string | null;
  includeDiagnostics: boolean;
  includeCrashLog: boolean;
}

export interface SubmitFeedbackResponse {
  id: string;
  createdAt: string;
}

export type TrayNoteStatus = "desktop" | "docked" | "hidden";

export interface TrayNoteSummary {
  id: string;
  title: string;
  color: import("./note").NoteColor;
  status: TrayNoteStatus;
  preview: string;
  updatedAt: string;
}

export interface HiddenNoteSummary {
  id: string;
  title: string;
  color: import("./note").NoteColor;
  preview: string;
  updatedAt: string;
}

export interface TraySnapshot {
  shortcuts: ShortcutConfig;
  visibleCount: number;
  hiddenCount: number;
  hasUpdate: boolean;
  updateReady?: boolean;
  notes: TrayNoteSummary[];
  hiddenNotes: HiddenNoteSummary[];
}

export const DEFAULT_SHORTCUTS: ShortcutConfig = {
  newNote: "CommandOrControl+Alt+N",
  showAll: "CommandOrControl+Alt+S",
  hideAll: null,
  cheatSheet: "CommandOrControl+Alt+Slash",
};

export const DEFAULT_DOCK_HIDE_MODE: DockHideMode = "strip";

export const DEFAULT_DOCK_STRIP_WIDTH = 10;
export const MIN_DOCK_STRIP_WIDTH = 2;
export const MAX_DOCK_STRIP_WIDTH = 20;

export const DEFAULT_DOCK_PEEK_WIDTH = 4;
export const MIN_DOCK_PEEK_WIDTH = 2;
export const MAX_DOCK_PEEK_WIDTH = 14;

export const DEFAULT_DOCK_HANDLE_LENGTH = 52;
export const MIN_DOCK_HANDLE_LENGTH = 24;
export const MAX_DOCK_HANDLE_LENGTH = 160;

export const DEFAULT_DOCUMENT_CONTENT_WIDTH = 768;
export const MIN_DOCUMENT_CONTENT_WIDTH = 480;
export const MAX_DOCUMENT_CONTENT_WIDTH = 1400;

export const DEFAULT_NOTE_FONT_SIZE = 14;
export const MIN_NOTE_FONT_SIZE = 11;
export const MAX_NOTE_FONT_SIZE = 24;

export const DEFAULT_DOCUMENT_FONT_SIZE = 14;
export const MIN_DOCUMENT_FONT_SIZE = 11;
export const MAX_DOCUMENT_FONT_SIZE = 28;

export function clampDocumentContentWidth(width: number): number {
  return Math.min(
    MAX_DOCUMENT_CONTENT_WIDTH,
    Math.max(MIN_DOCUMENT_CONTENT_WIDTH, Math.round(width))
  );
}

export function clampNoteFontSize(size: number): number {
  return Math.min(MAX_NOTE_FONT_SIZE, Math.max(MIN_NOTE_FONT_SIZE, Math.round(size)));
}

export function clampDocumentFontSize(size: number): number {
  return Math.min(
    MAX_DOCUMENT_FONT_SIZE,
    Math.max(MIN_DOCUMENT_FONT_SIZE, Math.round(size))
  );
}

const PUNCTUATION_SHORTCUT_LABELS: Record<string, string> = {
  Slash: "/",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Minus: "-",
  Equal: "=",
  Comma: ",",
  Period: ".",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
};

/**
 * Formats a Tauri accelerator string (e.g. `CommandOrControl+Alt+N`) into a concise
 * user-friendly display label (`Ctrl+Alt+N` on Windows/Linux, `⌘⌥N` or `Cmd+Alt+N` on macOS).
 */
export function formatShortcutLabel(shortcut: string | null | undefined): string {
  if (!shortcut) return "";
  const isMac =
    typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform);
  return shortcut
    .split("+")
    .map((part) => {
      const normalized = part.trim();
      switch (normalized) {
        case "CommandOrControl":
        case "CmdOrCtrl":
          return isMac ? "Cmd" : "Ctrl";
        case "Control":
          return "Ctrl";
        case "Super":
          return isMac ? "Cmd" : "Win";
        case "Space":
          return "Space";
        default: {
          if (normalized in PUNCTUATION_SHORTCUT_LABELS) {
            return PUNCTUATION_SHORTCUT_LABELS[normalized];
          }
          return normalized.replace(/^Key([A-Z])$/, "$1").replace(/^Digit(\d)$/, "$1");
        }
      }
    })
    .join("+");
}
