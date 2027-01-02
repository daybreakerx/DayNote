import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import {
  NOTE_COLORS,
  type CreateNoteInput,
  type DockEdge,
  type DockHideMode,
  type DockStatePayload,
  type MergePreviewPayload,
  type Note,
  type NoteColor,
  type NotePatch,
  type NoteUpdatedPayload,
  type TabSummary,
  type WindowTabsPayload,
} from "../../types/note";
import {
  clampDocumentContentWidth,
  clampDocumentFontSize,
  clampNoteFontSize,
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_DOCK_STRIP_WIDTH,
  DEFAULT_DOCUMENT_CONTENT_WIDTH,
  DEFAULT_DOCUMENT_FONT_SIZE,
  DEFAULT_NOTE_FONT_SIZE,
  DEFAULT_SHORTCUTS,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MAX_DOCK_STRIP_WIDTH,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
  MIN_DOCK_STRIP_WIDTH,
  type DirectorySwitchMode,
  type AppLanguage,
  type MarkdownFileAssocStatus,
  type NewNoteMode,
  type ResolvedLocale,
  type SetDefaultMarkdownResult,
  type SettingsSnapshot,
  type ShortcutAction,
  type ShortcutCheckResult,
  type ShortcutConfig,
  type TrashAssetsResult,
  type TrayNoteStatus,
  type TrayNoteSummary,
  type TraySnapshot,
  type UnreadableFile,
  type UnreferencedAssetsScan,
} from "../../types/settings";
import { clearBlobUrlCache } from "../resolveImageSrc";
import type { RecoverySnapshot } from "../../types/recovery";
import { shouldShowAboutUpdateDot } from "../../types/updater";
import {
  registerMockSkipUpdateVersionHandler,
  UPDATER_STATE_EVENT,
  updaterBridge,
} from "./updaterBridge";

export { isWin10CssFrame } from "../windowFrame";
export { documentBridge } from "./documentBridge";
export { notePopupBridge } from "./notePopupBridge";
export { telemetryBridge } from "./telemetryBridge";
export { UPDATER_STATE_EVENT, updaterBridge };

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

const MOCK_STORAGE_KEY = "daynote.mock.notes";
const MOCK_SETTINGS_KEY = "daynote.mock.settings";
const BOOTSTRAP_CONSUMED_KEY = "daynote.bootstrap.consumed";

const MAX_IMAGE_DATA_URL_CACHE_ENTRIES = 64;
const imageDataUrlCache = new Map<string, string>();
const mockImageStore = new Map<string, string>();

function setImageDataUrlCache(key: string, dataUrl: string): void {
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

function getImageDataUrlCache(key: string): string | undefined {
  const value = imageDataUrlCache.get(key);
  if (value !== undefined) {
    imageDataUrlCache.delete(key);
    imageDataUrlCache.set(key, value);
  }
  return value;
}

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

const mockInsertListeners = new Set<(payload: InsertMarkdownPayload) => void>();
const mockTargetListeners = new Set<(target: CheatSheetTarget | null) => void>();
const mockWindowTabsListeners = new Set<(payload: WindowTabsPayload) => void>();
const mockMergePreviewListeners = new Set<(payload: MergePreviewPayload) => void>();

interface MockWindowState {
  windowLabel: string;
  groupId: string | null;
  tabIds: string[];
  activeNoteId: string;
  pinned: boolean;
  collapsed: boolean;
  dockEdge: DockEdge | null;
}

const mockWindowStates = new Map<string, MockWindowState>();
let mockNoteIdSeq = 0;

export function resetMockWindowStateForTests(): void {
  mockWindowStates.clear();
  mockWindowTabsListeners.clear();
  mockNoteIdSeq = 0;
}

function promoteMockTabIntoVisibleSlots(
  tabIds: string[],
  currentActive: string,
  targetId: string,
  visibleSlots: number
): void {
  if (!Number.isFinite(visibleSlots)) return;
  const slots = Math.max(1, Math.floor(visibleSlots));
  const pos = tabIds.indexOf(targetId);
  if (pos < 0) return;
  if (slots >= tabIds.length || pos < slots) return;
  const [target] = tabIds.splice(pos, 1);
  if (slots === 1) {
    tabIds.unshift(target);
    return;
  }
  const lastSlot = slots - 1;
  if (tabIds[lastSlot] === currentActive) {
    const [displaced] = tabIds.splice(lastSlot - 1, 1);
    tabIds.splice(lastSlot - 1, 0, target);
    tabIds.splice(slots, 0, displaced);
  } else {
    tabIds.splice(lastSlot, 0, target);
  }
}

// Module-scoped cache so React 19 <StrictMode> double-invocations of useState initializers
// within the same document lifecycle receive the exact same consumed payload, while a true
// reload (F5 / Ctrl+R) resets this module variable and falls back to `sessionStorage`.
let cachedBootstrap: WindowBootstrapPayload | null | undefined;

const DEFAULT_MOCK_NOTE: Note = {
  meta: {
    id: "welcome-preview",
    title: "欢迎使用 DayNote",
    x: 120,
    y: 120,
    width: 340,
    height: 400,
    color: "yellow",
    pinned: false,
    collapsed: false,
    visible: true,
    dockEdge: null,
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  },
  content:
    "# 欢迎使用 DayNote\n\n" +
    "点击任意文字即可像 **Obsidian** 一样展开原始 Markdown 语法，移开光标自动恢复渲染。\n\n" +
    "- [ ] 双击顶部标题或按 `F2` 可重命名便签文件\n" +
    "- [ ] 按 `Ctrl+L` 或行首输入 `[] ` 可快速添加待办\n" +
    "- [x] 纯净本地 `.md` 存储，不污染你的 Obsidian Frontmatter\n" +
    "- [ ] 拖到屏幕左/右/上边缘可贴边隐藏，点锁图标可暂时保持展开\n" +
    "- [ ] 右键系统托盘图标可打开设置、切换存储目录与自定义快捷键\n\n" +
    "> 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n",
};

function loadMockNotes(): Note[] {
  if (typeof window === "undefined") return [DEFAULT_MOCK_NOTE];
  try {
    const raw = window.localStorage.getItem(MOCK_STORAGE_KEY);
    if (!raw) return [DEFAULT_MOCK_NOTE];
    const parsed = JSON.parse(raw) as Note[];
    return parsed.length > 0
      ? parsed.map((n, idx) => ({
          ...n,
          meta: {
            ...n.meta,
            title: n.meta.title || `新便签 ${idx + 1}`,
          },
        }))
      : [DEFAULT_MOCK_NOTE];
  } catch {
    return [DEFAULT_MOCK_NOTE];
  }
}

function saveMockNotes(notes: Note[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(MOCK_STORAGE_KEY, JSON.stringify(notes));
  } catch {
    // ignore storage errors in preview mode
  }
}

interface MockSettingsState {
  notesDir: string;
  autostartEnabled: boolean;
  shortcuts: ShortcutConfig;
  dockHideMode: DockHideMode;
  dockStripWidth: number;
  dockPeekWidth: number;
  dockHandleLength: number;
  defaultNoteColor: NoteColor;
  newNoteMode: NewNoteMode;
  documentContentWidth: number;
  noteFontSize: number;
  documentFontSize: number;
  language: AppLanguage;
  autoCheckUpdates: boolean;
  autoDownloadUpdates: boolean;
  notifiedUpdateVersion: string | null;
  skippedUpdateVersion: string | null;
  welcomeCloudGuideDismissed: boolean;
  telemetryEnabled: boolean;
}

const DEFAULT_MOCK_DIR = "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote\\notes";

function defaultMockSettings(): MockSettingsState {
  return {
    notesDir: DEFAULT_MOCK_DIR,
    autostartEnabled: false,
    shortcuts: { ...DEFAULT_SHORTCUTS },
    dockHideMode: DEFAULT_DOCK_HIDE_MODE,
    dockStripWidth: DEFAULT_DOCK_STRIP_WIDTH,
    dockPeekWidth: DEFAULT_DOCK_PEEK_WIDTH,
    dockHandleLength: DEFAULT_DOCK_HANDLE_LENGTH,
    defaultNoteColor: "yellow",
    newNoteMode: "window",
    documentContentWidth: DEFAULT_DOCUMENT_CONTENT_WIDTH,
    noteFontSize: DEFAULT_NOTE_FONT_SIZE,
    documentFontSize: DEFAULT_DOCUMENT_FONT_SIZE,
    language: "system",
    autoCheckUpdates: true,
    autoDownloadUpdates: false,
    notifiedUpdateVersion: null,
    skippedUpdateVersion: null,
    welcomeCloudGuideDismissed: false,
    telemetryEnabled: true,
  };
}

function loadMockSettings(): MockSettingsState {
  if (typeof window === "undefined") {
    return defaultMockSettings();
  }
  try {
    const raw = window.localStorage.getItem(MOCK_SETTINGS_KEY);
    if (!raw) {
      return defaultMockSettings();
    }
    const parsed = JSON.parse(raw) as Partial<MockSettingsState>;
    const dockHideMode: DockHideMode =
      parsed.dockHideMode === "tag" ? "tag" : "strip";
    const rawStrip =
      typeof parsed.dockStripWidth === "number" &&
      Number.isFinite(parsed.dockStripWidth)
        ? Math.round(parsed.dockStripWidth)
        : DEFAULT_DOCK_STRIP_WIDTH;
    const rawPeek =
      typeof parsed.dockPeekWidth === "number" && Number.isFinite(parsed.dockPeekWidth)
        ? Math.round(parsed.dockPeekWidth)
        : DEFAULT_DOCK_PEEK_WIDTH;
    const rawHandleLength =
      typeof parsed.dockHandleLength === "number" &&
      Number.isFinite(parsed.dockHandleLength)
        ? Math.round(parsed.dockHandleLength)
        : DEFAULT_DOCK_HANDLE_LENGTH;
    const defaultNoteColor: NoteColor =
      parsed.defaultNoteColor && NOTE_COLORS.includes(parsed.defaultNoteColor)
        ? parsed.defaultNoteColor
        : "yellow";
    const newNoteMode: NewNoteMode =
      parsed.newNoteMode === "tab" ? "tab" : "window";
    const documentContentWidth =
      typeof parsed.documentContentWidth === "number" &&
      Number.isFinite(parsed.documentContentWidth)
        ? clampDocumentContentWidth(parsed.documentContentWidth)
        : DEFAULT_DOCUMENT_CONTENT_WIDTH;
    const noteFontSize =
      typeof parsed.noteFontSize === "number" &&
      Number.isFinite(parsed.noteFontSize)
        ? clampNoteFontSize(parsed.noteFontSize)
        : DEFAULT_NOTE_FONT_SIZE;
    const documentFontSize =
      typeof parsed.documentFontSize === "number" &&
      Number.isFinite(parsed.documentFontSize)
        ? clampDocumentFontSize(parsed.documentFontSize)
        : DEFAULT_DOCUMENT_FONT_SIZE;
    const language: AppLanguage =
      parsed.language === "zh-CN" || parsed.language === "en" || parsed.language === "system"
        ? parsed.language
        : "system";
    return {
      notesDir: parsed.notesDir || DEFAULT_MOCK_DIR,
      autostartEnabled: Boolean(parsed.autostartEnabled),
      shortcuts: {
        newNote:
          parsed.shortcuts?.newNote !== undefined
            ? parsed.shortcuts.newNote
            : DEFAULT_SHORTCUTS.newNote,
        showAll:
          parsed.shortcuts?.showAll !== undefined
            ? parsed.shortcuts.showAll
            : DEFAULT_SHORTCUTS.showAll,
        hideAll:
          parsed.shortcuts?.hideAll !== undefined
            ? parsed.shortcuts.hideAll
            : DEFAULT_SHORTCUTS.hideAll,
        cheatSheet:
          parsed.shortcuts?.cheatSheet !== undefined
            ? parsed.shortcuts.cheatSheet
            : DEFAULT_SHORTCUTS.cheatSheet,
      },
      dockHideMode,
      dockStripWidth: Math.min(
        MAX_DOCK_STRIP_WIDTH,
        Math.max(MIN_DOCK_STRIP_WIDTH, rawStrip)
      ),
      dockPeekWidth: Math.min(
        MAX_DOCK_PEEK_WIDTH,
        Math.max(MIN_DOCK_PEEK_WIDTH, rawPeek)
      ),
      dockHandleLength: Math.min(
        MAX_DOCK_HANDLE_LENGTH,
        Math.max(MIN_DOCK_HANDLE_LENGTH, rawHandleLength)
      ),
      defaultNoteColor,
      newNoteMode,
      documentContentWidth,
      noteFontSize,
      documentFontSize,
      language,
      autoCheckUpdates:
        parsed.autoCheckUpdates !== undefined
          ? Boolean(parsed.autoCheckUpdates)
          : true,
      autoDownloadUpdates: Boolean(parsed.autoDownloadUpdates),
      notifiedUpdateVersion:
        typeof parsed.notifiedUpdateVersion === "string" &&
        parsed.notifiedUpdateVersion.trim().length > 0
          ? parsed.notifiedUpdateVersion.trim()
          : null,
      skippedUpdateVersion:
        typeof parsed.skippedUpdateVersion === "string" &&
        parsed.skippedUpdateVersion.trim().length > 0
          ? parsed.skippedUpdateVersion.trim()
          : null,
      welcomeCloudGuideDismissed: Boolean(parsed.welcomeCloudGuideDismissed),
      telemetryEnabled:
        parsed.telemetryEnabled !== undefined
          ? Boolean(parsed.telemetryEnabled)
          : true,
    };
  } catch {
    return defaultMockSettings();
  }
}

function saveMockSettings(next: MockSettingsState): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(MOCK_SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors in preview mode
  }
}

function toSettingsSnapshot(state: MockSettingsState): SettingsSnapshot {
  return {
    notesDir: state.notesDir,
    defaultNotesDir: DEFAULT_MOCK_DIR,
    isCustomNotesDir: state.notesDir !== DEFAULT_MOCK_DIR,
    envOverrideDir: null,
    autostartEnabled: state.autostartEnabled,
    autostartSupported: true,
    autostartMode: "registry",
    autostartNote: null,
    shortcuts: state.shortcuts,
    shortcutStatus: {
      newNoteConflict: null,
      showAllConflict: null,
      hideAllConflict: null,
      cheatSheetConflict: null,
    },
    dockHideMode: state.dockHideMode,
    dockStripWidth: state.dockStripWidth,
    dockPeekWidth: state.dockPeekWidth,
    dockHandleLength: state.dockHandleLength,
    defaultNoteColor: state.defaultNoteColor,
    newNoteMode: state.newNoteMode,
    documentContentWidth: state.documentContentWidth,
    noteFontSize: state.noteFontSize,
    documentFontSize: state.documentFontSize,
    language: state.language,
    resolvedLanguage: resolveMockLanguage(state.language),
    autoCheckUpdates: state.autoCheckUpdates,
    autoDownloadUpdates: state.autoDownloadUpdates,
    notifiedUpdateVersion: state.notifiedUpdateVersion,
    skippedUpdateVersion: state.skippedUpdateVersion,
    welcomeCloudGuideDismissed: state.welcomeCloudGuideDismissed,
    telemetryEnabled: state.telemetryEnabled,
  };
}

function resolveMockLanguage(language: AppLanguage): ResolvedLocale {
  if (language === "zh-CN" || language === "en") return language;
  if (typeof navigator !== "undefined" && navigator.language.toLowerCase().startsWith("zh")) {
    return "zh-CN";
  }
  return "en";
}

function nextDefaultMockTitle(notes: Note[]): string {
  const existing = new Set(notes.map((n) => n.meta.title.toLowerCase()));
  let idx = 1;
  while (existing.has(`新便签 ${idx}`.toLowerCase())) {
    idx += 1;
  }
  return `新便签 ${idx}`;
}

function getOrInitMockWindowState(windowLabel: string): MockWindowState {
  const notes = loadMockNotes();
  const noteMap = new Map(notes.map((n) => [n.meta.id, n]));
  const labelNoteId = windowLabel.startsWith("note-")
    ? windowLabel.slice("note-".length)
    : null;
  const resolveAnchorNote = (): Note =>
    (labelNoteId ? noteMap.get(labelNoteId) : undefined) ??
    notes[0] ??
    DEFAULT_MOCK_NOTE;
  let state = mockWindowStates.get(windowLabel);
  if (!state) {
    const first = resolveAnchorNote();
    state = {
      windowLabel,
      groupId: null,
      tabIds: [first.meta.id],
      activeNoteId: first.meta.id,
      pinned: first.meta.pinned,
      collapsed: first.meta.collapsed,
      dockEdge: first.meta.dockEdge ?? null,
    };
    mockWindowStates.set(windowLabel, state);
    return state;
  }
  state.tabIds = state.tabIds.filter((id) => noteMap.has(id));
  if (state.tabIds.length === 0) {
    const fallback = resolveAnchorNote();
    state.tabIds = [fallback.meta.id];
    state.activeNoteId = fallback.meta.id;
    state.groupId = null;
  } else {
    if (!state.tabIds.includes(state.activeNoteId)) {
      state.activeNoteId = state.tabIds[0];
    }
    state.groupId = state.tabIds.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null;
  }
  return state;
}

function buildMockWindowTabsPayload(windowLabel: string): WindowTabsPayload {
  const state = getOrInitMockWindowState(windowLabel);
  const notes = loadMockNotes();
  const noteMap = new Map(notes.map((n) => [n.meta.id, n]));
  const tabs: TabSummary[] = state.tabIds
    .map((id) => noteMap.get(id))
    .filter((n): n is Note => Boolean(n))
    .map((n) => ({
      id: n.meta.id,
      title: n.meta.title,
      color: n.meta.color,
    }));
  const activeNote =
    noteMap.get(state.activeNoteId) ??
    (state.tabIds.length > 0 ? noteMap.get(state.tabIds[0]) : undefined) ??
    notes[0] ??
    DEFAULT_MOCK_NOTE;

  return {
    windowLabel,
    groupId: tabs.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null,
    activeNote,
    tabs:
      tabs.length > 0
        ? tabs
        : [
            {
              id: activeNote.meta.id,
              title: activeNote.meta.title,
              color: activeNote.meta.color,
            },
          ],
    pinned: state.pinned,
    collapsed: state.collapsed,
    dockEdge: state.dockEdge,
  };
}

function notifyMockWindowTabs(payload: WindowTabsPayload): void {
  for (const listener of mockWindowTabsListeners) {
    listener(payload);
  }
}

export const noteBridge = {
  /**
   * Synchronously consumes the one-time bootstrap payload injected by Rust `initialization_script`.
   * Safe under React 19 `<StrictMode>` via module-level caching, while `sessionStorage` ensures
   * a manual page reload (F5 / Ctrl+R) skips the stale snapshot and fetches fresh disk state.
   */
  consumeBootstrap(expectedNoteId: string | null): WindowBootstrapPayload | null {
    if (typeof window === "undefined" || !isTauriRuntime()) return null;
    if (cachedBootstrap !== undefined) {
      if (
        cachedBootstrap &&
        expectedNoteId &&
        cachedBootstrap.note.meta.id !== expectedNoteId
      ) {
        return null;
      }
      return cachedBootstrap;
    }

    const payload = window.__DAYNOTE_BOOTSTRAP__;
    delete window.__DAYNOTE_BOOTSTRAP__;

    if (!payload || !payload.note?.meta?.id) {
      cachedBootstrap = null;
      return null;
    }
    if (expectedNoteId && payload.note.meta.id !== expectedNoteId) {
      cachedBootstrap = null;
      return null;
    }

    try {
      const key = `${BOOTSTRAP_CONSUMED_KEY}:${payload.note.meta.id}`;
      if (window.sessionStorage.getItem(key) === "1") {
        cachedBootstrap = null;
        return null;
      }
      window.sessionStorage.setItem(key, "1");
    } catch {
      // sessionStorage may be unavailable; still allow initial bootstrap
    }

    cachedBootstrap = payload;
    return payload;
  },

  async revealCurrentWindow(noteId: string | null): Promise<void> {
    if (!isTauriRuntime() || !noteId) return;
    try {
      await invoke<void>("reveal_note_window", { id: noteId });
    } catch {
      // Rust fallback timer guarantees visibility if IPC fails
    }
  },

  async listNotes(): Promise<Note[]> {
    if (isTauriRuntime()) {
      return invoke<Note[]>("list_notes");
    }
    return loadMockNotes();
  },

  async listNoteTitles(): Promise<string[]> {
    if (isTauriRuntime()) {
      return invoke<string[]>("list_note_titles");
    }
    return loadMockNotes()
      .map((item) => item.meta.title)
      .filter((title): title is string => Boolean(title));
  },

  async getNote(id: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("get_note", { id });
    }
    const notes = loadMockNotes();
    return notes.find((n) => n.meta.id === id) ?? notes[0];
  },

  async createNote(
    input?: CreateNoteInput,
    options?: { openWindow?: boolean }
  ): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("create_note", {
        input: input ?? null,
        openWindow: options?.openWindow ?? true,
      });
    }
    const notes = loadMockNotes();
    const now = new Date().toISOString();
    const note: Note = {
      meta: {
        id: `mock-${Date.now()}-${++mockNoteIdSeq}`,
        title: input?.title?.trim() || nextDefaultMockTitle(notes),
        x: input?.x ?? 140,
        y: input?.y ?? 140,
        width: input?.width ?? 320,
        height: input?.height ?? 360,
        color: input?.color ?? loadMockSettings().defaultNoteColor,
        pinned: input?.pinned ?? false,
        collapsed: false,
        visible: true,
        dockEdge: input?.dockEdge ?? null,
        createdAt: now,
        updatedAt: now,
      },
      content: input?.content ?? "",
    };
    saveMockNotes([note, ...notes]);
    return note;
  },

  async renameNote(id: string, title: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("rename_note", { id, title });
    }
    const trimmed = title.trim();
    if (!trimmed) {
      throw new Error("便签名称不能为空");
    }
    const notes = loadMockNotes();
    const idx = notes.findIndex((n) => n.meta.id === id);
    const base = idx >= 0 ? notes[idx] : DEFAULT_MOCK_NOTE;
    if (
      notes.some(
        (n) =>
          n.meta.id !== id &&
          n.meta.title.toLowerCase() === trimmed.toLowerCase()
      )
    ) {
      throw new Error(`已存在同名便签：${trimmed}`);
    }
    const updated: Note = {
      ...base,
      meta: {
        ...base.meta,
        title: trimmed,
        updatedAt: new Date().toISOString(),
      },
    };
    if (idx >= 0) {
      notes[idx] = updated;
      saveMockNotes(notes);
    }
    return updated;
  },

  async patchNote(
    id: string,
    patch: NotePatch,
    saveSeq?: number
  ): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("patch_note", {
        id,
        patch,
        saveSeq: saveSeq ?? null,
      });
    }
    const notes = loadMockNotes();
    const idx = notes.findIndex((n) => n.meta.id === id);
    const base = idx >= 0 ? notes[idx] : DEFAULT_MOCK_NOTE;
    const updated: Note = {
      meta: {
        ...base.meta,
        color: patch.color ?? base.meta.color,
        x: patch.x ?? base.meta.x,
        y: patch.y ?? base.meta.y,
        width: patch.width ?? base.meta.width,
        height: patch.height ?? base.meta.height,
        pinned: patch.pinned ?? base.meta.pinned,
        collapsed: patch.collapsed ?? base.meta.collapsed,
        visible: patch.visible ?? base.meta.visible,
        foldedHeadings: patch.foldedHeadings ?? base.meta.foldedHeadings,
        updatedAt: new Date().toISOString(),
      },
      content: patch.content ?? base.content,
    };
    if (idx >= 0) {
      notes[idx] = updated;
    } else {
      notes.unshift(updated);
    }
    saveMockNotes(notes);
    return updated;
  },

  async hideNote(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("hide_note", { id });
      return;
    }
    await this.patchNote(id, { visible: false });
  },

  async deleteNote(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("delete_note", { id });
      return;
    }
    const notes = loadMockNotes().filter((n) => n.meta.id !== id);
    saveMockNotes(notes);
  },

  async toggleNoteDock(id: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("toggle_note_dock", { id });
    }
    const notes = loadMockNotes();
    const idx = notes.findIndex((n) => n.meta.id === id);
    const base = idx >= 0 ? notes[idx] : DEFAULT_MOCK_NOTE;
    const nextEdge: DockEdge | null = base.meta.dockEdge ? null : "right";
    const updated: Note = {
      ...base,
      meta: {
        ...base.meta,
        dockEdge: nextEdge,
        updatedAt: new Date().toISOString(),
      },
    };
    if (idx >= 0) {
      notes[idx] = updated;
      saveMockNotes(notes);
    }
    return updated;
  },

  async setNoteDock(id: string, edge: DockEdge | null): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("set_note_dock", { id, edge });
    }
    const notes = loadMockNotes();
    const idx = notes.findIndex((n) => n.meta.id === id);
    const base = idx >= 0 ? notes[idx] : DEFAULT_MOCK_NOTE;
    const updated: Note = {
      ...base,
      meta: { ...base.meta, dockEdge: edge, updatedAt: new Date().toISOString() },
    };
    if (idx >= 0) {
      notes[idx] = updated;
      saveMockNotes(notes);
    }
    return updated;
  },

  async toggleDockAutoHidePause(id: string): Promise<DockStatePayload> {
    if (isTauriRuntime()) {
      return invoke<DockStatePayload>("toggle_dock_auto_hide_pause", { id });
    }
    const note = await this.getNote(id);
    return {
      noteId: id,
      dockEdge: note.meta.dockEdge ?? null,
      visualState: note.meta.dockEdge ? "expanded" : "normal",
      autoHidePaused: Boolean(note.meta.dockEdge),
      dockHideMode: loadMockSettings().dockHideMode,
    };
  },

  async hideDockedNote(id: string): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke<void>("hide_docked_note", { id });
  },

  async notifyNoteActivity(
    id: string,
    typing: boolean,
    holdOpen?: boolean,
    selectionHold?: boolean
  ): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke<void>("notify_note_activity", {
      id,
      typing,
      holdOpen: holdOpen ?? null,
      selectionHold: selectionHold ?? null,
    });
  },

  async getDockState(id: string): Promise<DockStatePayload> {
    if (isTauriRuntime()) {
      return invoke<DockStatePayload>("get_dock_state", { id });
    }
    const note = await this.getNote(id);
    return {
      noteId: id,
      dockEdge: note.meta.dockEdge ?? null,
      visualState: note.meta.dockEdge ? "expanded" : "normal",
      autoHidePaused: false,
      dockHideMode: loadMockSettings().dockHideMode,
    };
  },

  async subscribeDockState(
    idOrLabel: string,
    onState: (payload: DockStatePayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const unlisten = await listen<DockStatePayload>(DOCK_STATE_EVENT, (event) => {
      if (
        event.payload.windowLabel === idOrLabel ||
        event.payload.noteId === idOrLabel
      ) {
        onState(event.payload);
      }
    });
    return unlisten;
  },

  async getWindowState(windowLabel: string): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("get_window_state", { windowLabel });
    }
    return buildMockWindowTabsPayload(windowLabel);
  },

  async createTabInWindow(
    windowLabel: string,
    color?: NoteColor,
    visibleSlots?: number
  ): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("create_tab_in_window", {
        windowLabel,
        color: color ?? null,
        visibleSlots: visibleSlots ?? null,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    const created = await this.createNote({ color });
    const prevActive = state.activeNoteId;
    if (!state.tabIds.includes(created.meta.id)) {
      state.tabIds = [...state.tabIds, created.meta.id];
    }
    if (visibleSlots !== undefined) {
      promoteMockTabIntoVisibleSlots(
        state.tabIds,
        prevActive,
        created.meta.id,
        visibleSlots
      );
    }
    state.activeNoteId = created.meta.id;
    state.groupId = state.tabIds.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null;
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async switchWindowTab(
    windowLabel: string,
    noteId: string,
    visibleSlots?: number
  ): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("switch_window_tab", {
        windowLabel,
        noteId,
        visibleSlots: visibleSlots ?? null,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    if (state.tabIds.includes(noteId)) {
      const prevActive = state.activeNoteId;
      if (visibleSlots !== undefined) {
        promoteMockTabIntoVisibleSlots(
          state.tabIds,
          prevActive,
          noteId,
          visibleSlots
        );
      }
      state.activeNoteId = noteId;
    }
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async reorderWindowTabs(
    windowLabel: string,
    orderedNoteIds: string[]
  ): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("reorder_window_tabs", {
        windowLabel,
        orderedNoteIds,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    const existingSet = new Set(state.tabIds);
    if (
      orderedNoteIds.length === state.tabIds.length &&
      orderedNoteIds.every((id) => existingSet.has(id))
    ) {
      state.tabIds = [...orderedNoteIds];
    }
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async detachTabToWindow(
    windowLabel: string,
    noteId: string,
    x?: number,
    y?: number
  ): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("detach_tab_to_window", {
        windowLabel,
        noteId,
        x: x ?? null,
        y: y ?? null,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    state.tabIds = state.tabIds.filter((id) => id !== noteId);
    if (x !== undefined || y !== undefined) {
      await this.patchNote(noteId, { x, y, visible: true });
    }
    if (state.activeNoteId === noteId && state.tabIds.length > 0) {
      state.activeNoteId = state.tabIds[0];
    }
    state.groupId = state.tabIds.length >= 2 ? state.groupId : null;
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async closeTabInWindow(windowLabel: string, noteId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_tab_in_window", { windowLabel, noteId });
      return;
    }
    const state = getOrInitMockWindowState(windowLabel);
    await this.patchNote(noteId, { visible: false });
    state.tabIds = state.tabIds.filter((id) => id !== noteId);
    if (state.tabIds.length > 0) {
      if (state.activeNoteId === noteId) {
        state.activeNoteId = state.tabIds[0];
      }
      state.groupId = state.tabIds.length >= 2 ? state.groupId : null;
      notifyMockWindowTabs(buildMockWindowTabsPayload(windowLabel));
    }
  },

  async hideWindowNotes(windowLabel: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("hide_window_notes", { windowLabel });
      return;
    }
    const state = getOrInitMockWindowState(windowLabel);
    const notes = loadMockNotes().map((n) =>
      state.tabIds.includes(n.meta.id)
        ? { ...n, meta: { ...n.meta, visible: false } }
        : n
    );
    saveMockNotes(notes);
  },

  async mergeAllIntoWindow(windowLabel: string): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("merge_all_into_window", {
        windowLabel,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    const visibleIds = loadMockNotes()
      .filter((n) => n.meta.visible)
      .map((n) => n.meta.id);
    const merged = [...state.tabIds];
    for (const id of visibleIds) {
      if (!merged.includes(id)) {
        merged.push(id);
      }
    }
    state.tabIds = merged;
    state.groupId = merged.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null;
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async patchWindowMeta(
    windowLabel: string,
    patch: { pinned?: boolean; collapsed?: boolean }
  ): Promise<WindowTabsPayload> {
    if (isTauriRuntime()) {
      return invoke<WindowTabsPayload>("patch_window_meta", {
        windowLabel,
        pinned: patch.pinned ?? null,
        collapsed: patch.collapsed ?? null,
      });
    }
    const state = getOrInitMockWindowState(windowLabel);
    if (patch.pinned !== undefined) {
      state.pinned = patch.pinned;
    }
    if (patch.collapsed !== undefined) {
      state.collapsed = patch.collapsed;
    }
    const notes = loadMockNotes().map((n) =>
      state.tabIds.includes(n.meta.id)
        ? {
            ...n,
            meta: {
              ...n.meta,
              pinned: patch.pinned ?? n.meta.pinned,
              collapsed: patch.collapsed ?? n.meta.collapsed,
            },
          }
        : n
    );
    saveMockNotes(notes);
    const payload = buildMockWindowTabsPayload(windowLabel);
    notifyMockWindowTabs(payload);
    return payload;
  },

  async subscribeWindowCloseFlush(
    cb: (token: number) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<{ token: number }>(WINDOW_CLOSE_FLUSH_EVENT, (event) =>
        cb(event.payload.token)
      );
    }
    return () => {};
  },

  async ackWindowCloseFlush(token: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("ack_window_close_flush", { token });
    }
  },

  async confirmWindowClose(token: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("confirm_window_close", { token });
    }
  },

  async subscribeWindowTabs(
    cb: (payload: WindowTabsPayload) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<WindowTabsPayload>(WINDOW_TABS_CHANGED_EVENT, (event) =>
        cb(event.payload)
      );
    }
    mockWindowTabsListeners.add(cb);
    return () => {
      mockWindowTabsListeners.delete(cb);
    };
  },

  async subscribeMergePreview(
    cb: (payload: MergePreviewPayload) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<MergePreviewPayload>(MERGE_PREVIEW_EVENT, (event) =>
        cb(event.payload)
      );
    }
    mockMergePreviewListeners.add(cb);
    return () => {
      mockMergePreviewListeners.delete(cb);
    };
  },

  async subscribeNoteUpdated(
    noteId: string,
    onUpdated: (payload: NoteUpdatedPayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const unlisten = await listen<NoteUpdatedPayload>(NOTE_UPDATED_EVENT, (event) => {
      if (event.payload.noteId === noteId) {
        onUpdated(event.payload);
      }
    });
    return unlisten;
  },

  async startWindowDragging(): Promise<void> {
    if (!isTauriRuntime()) return;
    await getCurrentWindow().startDragging();
  },

  async closeCurrentWindow(): Promise<void> {
    if (isTauriRuntime()) {
      try {
        await getCurrentWindow().close();
        return;
      } catch {
        // Fall through to window.close()
      }
    }
    if (typeof window !== "undefined") {
      window.close();
    }
  },

  async setWindowHeight(fallbackWidth: number, height: number): Promise<void> {
    if (!isTauriRuntime()) return;
    const win = getCurrentWindow();
    let width = fallbackWidth;
    try {
      const [factor, size] = await Promise.all([win.scaleFactor(), win.innerSize()]);
      width = Math.round(size.width / factor);
    } catch {
      // fall back to persisted width
    }
    await win.setSize(new LogicalSize(Math.max(240, width), Math.max(44, height)));
  },

  async openExternalUrl(url: string): Promise<void> {
    const trimmed = url.trim();
    if (!/^https?:\/\//i.test(trimmed)) return;
    if (isTauriRuntime()) {
      await invoke<void>("open_external_url", { url: trimmed });
      return;
    }
    window.open(trimmed, "_blank", "noopener,noreferrer");
  },

  async openOrCreateWikilink(
    title: string,
    anchorNoteId?: string
  ): Promise<Note> {
    const trimmed = title.trim();
    if (isTauriRuntime()) {
      return invoke<Note>("open_or_create_note_by_title", {
        title: trimmed,
        anchorNoteId: anchorNoteId ?? null,
      });
    }
    const notes = loadMockNotes();
    const existing = notes.find(
      (n) => n.meta.title.toLowerCase() === trimmed.toLowerCase()
    );
    if (existing) {
      return this.patchNote(existing.meta.id, { visible: true });
    }
    return this.createNote({ title: trimmed, anchorNoteId });
  },

  async savePastedImage(
    mimeType: string,
    bytes: Uint8Array
  ): Promise<{ relPath: string; fileName: string }> {
    if (isTauriRuntime()) {
      return invoke<{ relPath: string; fileName: string }>("save_pasted_image", {
        mimeType,
        bytes: Array.from(bytes),
      });
    }
    const ext =
      mimeType === "image/jpeg"
        ? "jpg"
        : mimeType === "image/webp"
          ? "webp"
          : mimeType === "image/gif"
            ? "gif"
            : "png";
    const fileName = `pasted-${Date.now()}.${ext}`;
    const relPath = `assets/${fileName}`;
    let binary = "";
    for (let i = 0; i < bytes.length; i += 1) {
      binary += String.fromCharCode(bytes[i]);
    }
    const dataUrl = `data:${mimeType || "image/png"};base64,${btoa(binary)}`;
    mockImageStore.set(relPath, dataUrl);
    setImageDataUrlCache(relPath, dataUrl);
    return { relPath, fileName };
  },

  async readNoteImage(relPath: string): Promise<string | null> {
    const normalized = relPath.trim().replace(/\\/g, "/");
    if (!normalized) return null;
    if (/^(https?:|data:image\/)/i.test(normalized)) {
      return normalized;
    }
    const cached = getImageDataUrlCache(normalized);
    if (cached) return cached;

    if (isTauriRuntime()) {
      try {
        const dataUrl = await invoke<string>("read_note_image", {
          relPath: normalized,
        });
        setImageDataUrlCache(normalized, dataUrl);
        return dataUrl;
      } catch {
        return null;
      }
    }
    return mockImageStore.get(normalized) ?? null;
  },

  clearImageCache(): void {
    imageDataUrlCache.clear();
    clearBlobUrlCache();
  },
};

export const settingsBridge = {
  async getSettings(): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("get_settings");
    }
    return toSettingsSnapshot(loadMockSettings());
  },

  async pickNotesDirectory(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("pick_notes_directory");
    }
    const current = loadMockSettings().notesDir;
    return window.prompt("模拟选择数据目录（浏览器预览模式）", current);
  },

  async changeNotesDirectory(
    targetDir: string,
    mode: DirectorySwitchMode
  ): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("change_notes_directory", {
        targetDir,
        mode,
      });
    }
    const next = { ...loadMockSettings(), notesDir: targetDir.trim() || DEFAULT_MOCK_DIR };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async resetNotesDirectory(mode: DirectorySwitchMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("reset_notes_directory", { mode });
    }
    const next = { ...loadMockSettings(), notesDir: DEFAULT_MOCK_DIR };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async openNotesDirectory(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_notes_directory");
    }
  },

  async getUnreadableFiles(): Promise<UnreadableFile[]> {
    if (isTauriRuntime()) {
      return invoke<UnreadableFile[]>("get_unreadable_files");
    }
    return [];
  },

  async setAutostartEnabled(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_autostart_enabled", { enabled });
    }
    const next = { ...loadMockSettings(), autostartEnabled: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async openSystemStartupSettings(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_system_startup_settings");
    }
  },

  async getMarkdownFileAssocStatus(): Promise<MarkdownFileAssocStatus> {
    if (isTauriRuntime()) {
      return invoke<MarkdownFileAssocStatus>("get_markdown_file_assoc_status");
    }
    return {
      supported: true,
      isDefault: false,
      currentHandler: "Visual Studio Code",
      canSetDirectly: false,
      deepLinkSupported: true,
    };
  },

  async setDefaultMarkdownHandler(): Promise<SetDefaultMarkdownResult> {
    if (isTauriRuntime()) {
      return invoke<SetDefaultMarkdownResult>("set_default_markdown_handler");
    }
    return {
      status: {
        supported: true,
        isDefault: true,
        currentHandler: "DayNote",
        canSetDirectly: false,
        deepLinkSupported: true,
      },
      openedSystemSettings: false,
    };
  },

  async openSystemDefaultAppsSettings(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_system_default_apps_settings");
    }
  },

  async scanUnreferencedAssets(): Promise<UnreferencedAssetsScan> {
    if (isTauriRuntime()) {
      return invoke<UnreferencedAssetsScan>("scan_unreferenced_assets");
    }
    return {
      items: [],
      totalBytes: 0,
      scannedMarkdownCount: loadMockNotes().length,
      skippedRecentCount: 0,
    };
  },

  async trashUnreferencedAssets(relPaths: string[]): Promise<TrashAssetsResult> {
    if (isTauriRuntime()) {
      return invoke<TrashAssetsResult>("trash_unreferenced_assets", { relPaths });
    }
    for (const rel of relPaths) {
      mockImageStore.delete(rel);
      imageDataUrlCache.delete(rel);
    }
    return {
      deletedCount: relPaths.length,
      freedBytes: 0,
      failed: [],
    };
  },

  async revealAssetInFolder(relPath: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("reveal_asset_in_folder", { relPath });
    }
  },

  async checkShortcutAvailability(
    action: ShortcutAction,
    shortcut: string
  ): Promise<ShortcutCheckResult> {
    if (isTauriRuntime()) {
      return invoke<ShortcutCheckResult>("check_shortcut_availability", {
        action,
        shortcut,
      });
    }
    const current = loadMockSettings().shortcuts;
    const normalized = shortcut.trim().toLowerCase();
    const entries: Array<[ShortcutAction, string | null]> = [
      ["newNote", current.newNote],
      ["showAll", current.showAll],
      ["hideAll", current.hideAll],
      ["cheatSheet", current.cheatSheet],
    ];
    for (const [key, val] of entries) {
      if (key !== action && val && val.trim().toLowerCase() === normalized) {
        return {
          available: false,
          conflictReason: "与另一个 DayNote 快捷键重复",
        };
      }
    }
    return { available: true, conflictReason: null };
  },

  async updateShortcuts(shortcuts: ShortcutConfig): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_shortcuts", { shortcuts });
    }
    const next = { ...loadMockSettings(), shortcuts };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockHideMode(mode: DockHideMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_hide_mode", { mode });
    }
    const next = { ...loadMockSettings(), dockHideMode: mode };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockStripWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(
      MAX_DOCK_STRIP_WIDTH,
      Math.max(MIN_DOCK_STRIP_WIDTH, Math.round(width))
    );
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_strip_width", { width: clamped });
    }
    const next = { ...loadMockSettings(), dockStripWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockPeekWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(
      MAX_DOCK_PEEK_WIDTH,
      Math.max(MIN_DOCK_PEEK_WIDTH, Math.round(width))
    );
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_peek_width", { width: clamped });
    }
    const next = { ...loadMockSettings(), dockPeekWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockHandleLength(length: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(
      MAX_DOCK_HANDLE_LENGTH,
      Math.max(MIN_DOCK_HANDLE_LENGTH, Math.round(length))
    );
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_handle_length", { length: clamped });
    }
    const next = { ...loadMockSettings(), dockHandleLength: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDefaultNoteColor(color: NoteColor): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_default_note_color", { color });
    }
    const next = { ...loadMockSettings(), defaultNoteColor: color };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateNewNoteMode(mode: NewNoteMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_new_note_mode", { mode });
    }
    const next = { ...loadMockSettings(), newNoteMode: mode };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDocumentContentWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = clampDocumentContentWidth(width);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_document_content_width", {
        width: clamped,
      });
    }
    const next = { ...loadMockSettings(), documentContentWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateNoteFontSize(size: number): Promise<SettingsSnapshot> {
    const clamped = clampNoteFontSize(size);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_note_font_size", { size: clamped });
    }
    const next = { ...loadMockSettings(), noteFontSize: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDocumentFontSize(size: number): Promise<SettingsSnapshot> {
    const clamped = clampDocumentFontSize(size);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_document_font_size", {
        size: clamped,
      });
    }
    const next = { ...loadMockSettings(), documentFontSize: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAppLanguage(language: AppLanguage): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_app_language", { language });
    }
    const next = { ...loadMockSettings(), language };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAutoCheckUpdates(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_auto_check_updates", { enabled });
    }
    const next = { ...loadMockSettings(), autoCheckUpdates: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAutoDownloadUpdates(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_auto_download_updates", { enabled });
    }
    const next = { ...loadMockSettings(), autoDownloadUpdates: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async skipUpdateVersion(version: string | null): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("skip_update_version", { version });
    }
    const trimmed = version?.trim() || null;
    const next = { ...loadMockSettings(), skippedUpdateVersion: trimmed };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async dismissWelcomeCloudGuide(): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("dismiss_welcome_cloud_guide");
    }
    const next = { ...loadMockSettings(), welcomeCloudGuideDismissed: true };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setTelemetryEnabled(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_telemetry_enabled", { enabled });
    }
    const next = { ...loadMockSettings(), telemetryEnabled: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async subscribeSettingsChanged(
    onChanged: (snapshot: SettingsSnapshot) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<SettingsSnapshot>(SETTINGS_CHANGED_EVENT, (event) =>
      onChanged(event.payload)
    );
  },

  async openWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_settings_window");
    }
  },

  async closeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_settings_window");
    }
  },
};

function buildMockPreview(content: string): string {
  return content
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, 6)
    .join("\n");
}

function resolveMockTrayStatus(note: Note): TrayNoteStatus {
  if (!note.meta.visible) return "hidden";
  if (note.meta.dockEdge) return "docked";
  return "desktop";
}

export const trayBridge = {
  async getSnapshot(): Promise<TraySnapshot> {
    if (isTauriRuntime()) {
      return invoke<TraySnapshot>("get_tray_snapshot");
    }
    const notes = loadMockNotes();
    const summaries: TrayNoteSummary[] = notes.map((n) => ({
      id: n.meta.id,
      title: n.meta.title,
      color: n.meta.color,
      status: resolveMockTrayStatus(n),
      preview: buildMockPreview(n.content),
      updatedAt: n.meta.updatedAt,
    }));
    const hiddenNotes = notes
      .filter((n) => !n.meta.visible)
      .map((n) => ({
        id: n.meta.id,
        title: n.meta.title,
        color: n.meta.color,
        preview: buildMockPreview(n.content),
        updatedAt: n.meta.updatedAt,
      }));
    const visibleCount = notes.filter((n) => n.meta.visible).length;
    const mockSettings = loadMockSettings();
    const mockUpdater = await updaterBridge.getStatus();
    return {
      shortcuts: mockSettings.shortcuts,
      visibleCount,
      hiddenCount: notes.length - visibleCount,
      hasUpdate: shouldShowAboutUpdateDot(
        mockUpdater,
        mockSettings.skippedUpdateVersion
      ),
      updateReady: mockUpdater.status === "readyToInstall",
      notes: summaries,
      hiddenNotes,
    };
  },

  async subscribeRefresh(onRefresh: (snapshot: TraySnapshot) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<TraySnapshot>(TRAY_REFRESH_EVENT, (event) =>
      onRefresh(event.payload)
    );
  },

  async showPreview(noteId: string, anchorOffsetY: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_show_preview", { noteId, anchorOffsetY });
    }
  },

  async hidePreview(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_hide_preview");
    }
  },

  async getLatestPreview(): Promise<TrayNoteSummary | null> {
    if (isTauriRuntime()) {
      return invoke<TrayNoteSummary | null>("tray_get_latest_preview");
    }
    return null;
  },

  async subscribePreview(
    onPreview: (summary: TrayNoteSummary) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<TrayNoteSummary>(TRAY_PREVIEW_EVENT, (event) =>
      onPreview(event.payload)
    );
  },

  async focusNote(noteId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_focus_note", { noteId });
      return;
    }
    await noteBridge.patchNote(noteId, { visible: true });
  },

  async hideNote(noteId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_hide_note", { noteId });
      return;
    }
    await noteBridge.patchNote(noteId, { visible: false });
  },

  async createNewNote(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_create_note");
      return;
    }
    await noteBridge.createNote();
  },

  async showAllNotes(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_show_all_notes");
      return;
    }
    const notes = loadMockNotes().map((n) => ({
      ...n,
      meta: { ...n.meta, visible: true },
    }));
    saveMockNotes(notes);
  },

  async hideAllNotes(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_hide_all_notes");
      return;
    }
    const notes = loadMockNotes().map((n) => ({
      ...n,
      meta: { ...n.meta, visible: false },
    }));
    saveMockNotes(notes);
  },

  async restoreNote(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_restore_note", { id });
      return;
    }
    await noteBridge.patchNote(id, { visible: true });
  },

  async openSettings(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_settings_window");
    }
  },

  async openCheatSheet(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_open_cheatsheet");
    }
  },

  async checkUpdates(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_check_updates");
      return;
    }
    await updaterBridge.checkForUpdates();
  },

  async quitApp(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("tray_quit_app");
    }
  },

  async hideTrayMenu(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("hide_tray_menu");
    }
  },
};

registerMockSkipUpdateVersionHandler((version) =>
  settingsBridge.skipUpdateVersion(version)
);

function resolveMockCheatSheetTarget(): CheatSheetTarget | null {
  const notes = loadMockNotes();
  const visible = notes.find((n) => n.meta.visible) ?? null;
  if (!visible) return null;
  return {
    windowLabel: `note-${visible.meta.id}`,
    noteId: visible.meta.id,
    title: visible.meta.title,
  };
}

export const cheatsheetBridge = {
  async openWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_cheatsheet_window");
    }
  },

  async closeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_cheatsheet_window");
    }
  },

  async setAlwaysOnTop(pinned: boolean): Promise<void> {
    if (isTauriRuntime()) {
      await getCurrentWindow().setAlwaysOnTop(pinned);
    }
  },

  async getTarget(): Promise<CheatSheetTarget | null> {
    if (isTauriRuntime()) {
      return invoke<CheatSheetTarget | null>("get_cheatsheet_target");
    }
    return resolveMockCheatSheetTarget();
  },

  async subscribeTargetChanged(
    cb: (target: CheatSheetTarget | null) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<CheatSheetTarget | null>(
        CHEATSHEET_TARGET_CHANGED_EVENT,
        (event) => cb(event.payload ?? null)
      );
    }
    mockTargetListeners.add(cb);
    return () => {
      mockTargetListeners.delete(cb);
    };
  },

  async insertMarkdown(payload: InsertMarkdownPayload): Promise<CheatSheetTarget> {
    if (isTauriRuntime()) {
      return invoke<CheatSheetTarget>("insert_markdown_into_last_note", {
        payload,
      });
    }
    const target = resolveMockCheatSheetTarget();
    if (!target) {
      throw new Error("请先打开一张便签");
    }
    for (const listener of mockInsertListeners) {
      listener(payload);
    }
    for (const listener of mockTargetListeners) {
      listener(target);
    }
    return target;
  },

  async subscribeInsertMarkdown(
    cb: (payload: InsertMarkdownPayload) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<InsertMarkdownPayload>(INSERT_MARKDOWN_EVENT, (event) =>
        cb(event.payload)
      );
    }
    mockInsertListeners.add(cb);
    return () => {
      mockInsertListeners.delete(cb);
    };
  },
};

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

export const windowBridge = {
  async revealUtilityWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("reveal_utility_window");
    } catch {
      // Rust fallback timer guarantees visibility if IPC fails
    }
  },
};

export const tooltipBridge = {
  async showNativeTooltip(request: NativeTooltipPayload): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    try {
      return await invoke<boolean>("show_native_tooltip", { request });
    } catch {
      return false;
    }
  },

  async hideNativeTooltip(tooltipId?: string): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("hide_native_tooltip", {
        tooltipId: tooltipId ?? null,
      });
    } catch {
      // Ignore best-effort hide errors
    }
  },
};

export const recoveryBridge = {
  async reportFrontendError(
    source: string,
    message: string,
    stack?: string | null
  ): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("report_frontend_error", {
        source,
        message,
        stack: stack ?? null,
      });
    } catch {
      // Never throw while reporting errors
    }
  },

  async getState(): Promise<RecoverySnapshot> {
    if (isTauriRuntime()) {
      return invoke<RecoverySnapshot>("get_recovery_state");
    }
    return {
      active: true,
      reason: "crashLoop",
      consecutiveCrashes: 2,
      currentVersion: "0.2.2",
      crashLogPath:
        "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote\\logs\\crash.log",
      lastCrashExcerpt:
        "=== DayNote Panic | 2026-12-27T12:00:00Z | v0.2.2 | thread=main ===\nPayload: preview simulated panic\nLocation: src/lib.rs:42:5",
      notesDir: DEFAULT_MOCK_DIR,
      configDir:
        "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote",
      isMsix: false,
    };
  },

  async openNotesDir(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_open_notes_dir");
    }
  },

  async openLogsDir(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_open_logs_dir");
    }
  },

  async resetLayout(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("recovery_reset_layout");
    }
    return `meta.json.backup-${Math.floor(Date.now() / 1000)}`;
  },

  async resetSettings(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("recovery_reset_settings");
    }
    return `settings.json.backup-${Math.floor(Date.now() / 1000)}`;
  },

  async relaunchNormal(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_relaunch_normal");
    }
  },

  async quitApp(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_quit_app");
    }
  },
};

export {
  SETTINGS_SELECT_SECTION_EVENT,
  SYNC_CHANGED_EVENT,
  syncBridge,
} from "./syncBridge";
