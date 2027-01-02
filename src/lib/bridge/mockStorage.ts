import {
  type DockEdge,
  type DockHideMode,
  type MergePreviewPayload,
  NOTE_COLORS,
  type Note,
  type NoteColor,
  type TabSummary,
  type WindowTabsPayload,
} from "../../types/note";
import {
  type AppLanguage,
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
  type NewNoteMode,
  type ResolvedLocale,
  type SettingsSnapshot,
  type ShortcutConfig,
} from "../../types/settings";
import type { CheatSheetTarget, InsertMarkdownPayload } from "./runtime";

export const MOCK_STORAGE_KEY = "daynote.mock.notes";
export const MOCK_SETTINGS_KEY = "daynote.mock.settings";
export const BOOTSTRAP_CONSUMED_KEY = "daynote.bootstrap.consumed";

export const DEFAULT_MOCK_DIR =
  "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote\\notes";

export const mockImageStore = new Map<string, string>();

export const mockInsertListeners = new Set<(payload: InsertMarkdownPayload) => void>();
export const mockTargetListeners = new Set<(target: CheatSheetTarget | null) => void>();
export const mockWindowTabsListeners = new Set<(payload: WindowTabsPayload) => void>();
export const mockMergePreviewListeners = new Set<(payload: MergePreviewPayload) => void>();

export interface MockWindowState {
  windowLabel: string;
  groupId: string | null;
  tabIds: string[];
  activeNoteId: string;
  pinned: boolean;
  collapsed: boolean;
  dockEdge: DockEdge | null;
}

export const mockWindowStates = new Map<string, MockWindowState>();
let mockNoteIdSeq = 0;

export function nextMockNoteIdSeq(): number {
  mockNoteIdSeq += 1;
  return mockNoteIdSeq;
}

export function resetMockWindowStateForTests(): void {
  mockWindowStates.clear();
  mockWindowTabsListeners.clear();
  mockNoteIdSeq = 0;
}

export function promoteMockTabIntoVisibleSlots(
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

export const DEFAULT_MOCK_NOTE: Note = {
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

export function loadMockNotes(): Note[] {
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

export function saveMockNotes(notes: Note[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(MOCK_STORAGE_KEY, JSON.stringify(notes));
  } catch {
    // ignore storage errors in preview mode
  }
}

export interface MockSettingsState {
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
  receiveBetaUpdates: boolean;
  notifiedUpdateVersion: string | null;
  skippedUpdateVersion: string | null;
  welcomeCloudGuideDismissed: boolean;
  telemetryEnabled: boolean;
}

export function defaultMockSettings(): MockSettingsState {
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
    receiveBetaUpdates: false,
    notifiedUpdateVersion: null,
    skippedUpdateVersion: null,
    welcomeCloudGuideDismissed: false,
    telemetryEnabled: true,
  };
}

export function loadMockSettings(): MockSettingsState {
  if (typeof window === "undefined") {
    return defaultMockSettings();
  }
  try {
    const raw = window.localStorage.getItem(MOCK_SETTINGS_KEY);
    if (!raw) {
      return defaultMockSettings();
    }
    const parsed = JSON.parse(raw) as Partial<MockSettingsState>;
    const dockHideMode: DockHideMode = parsed.dockHideMode === "tag" ? "tag" : "strip";
    const rawStrip =
      typeof parsed.dockStripWidth === "number" && Number.isFinite(parsed.dockStripWidth)
        ? Math.round(parsed.dockStripWidth)
        : DEFAULT_DOCK_STRIP_WIDTH;
    const rawPeek =
      typeof parsed.dockPeekWidth === "number" && Number.isFinite(parsed.dockPeekWidth)
        ? Math.round(parsed.dockPeekWidth)
        : DEFAULT_DOCK_PEEK_WIDTH;
    const rawHandleLength =
      typeof parsed.dockHandleLength === "number" && Number.isFinite(parsed.dockHandleLength)
        ? Math.round(parsed.dockHandleLength)
        : DEFAULT_DOCK_HANDLE_LENGTH;
    const defaultNoteColor: NoteColor =
      parsed.defaultNoteColor && NOTE_COLORS.includes(parsed.defaultNoteColor)
        ? parsed.defaultNoteColor
        : "yellow";
    const newNoteMode: NewNoteMode = parsed.newNoteMode === "tab" ? "tab" : "window";
    const documentContentWidth =
      typeof parsed.documentContentWidth === "number" &&
      Number.isFinite(parsed.documentContentWidth)
        ? clampDocumentContentWidth(parsed.documentContentWidth)
        : DEFAULT_DOCUMENT_CONTENT_WIDTH;
    const noteFontSize =
      typeof parsed.noteFontSize === "number" && Number.isFinite(parsed.noteFontSize)
        ? clampNoteFontSize(parsed.noteFontSize)
        : DEFAULT_NOTE_FONT_SIZE;
    const documentFontSize =
      typeof parsed.documentFontSize === "number" && Number.isFinite(parsed.documentFontSize)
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
      dockStripWidth: Math.min(MAX_DOCK_STRIP_WIDTH, Math.max(MIN_DOCK_STRIP_WIDTH, rawStrip)),
      dockPeekWidth: Math.min(MAX_DOCK_PEEK_WIDTH, Math.max(MIN_DOCK_PEEK_WIDTH, rawPeek)),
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
        parsed.autoCheckUpdates !== undefined ? Boolean(parsed.autoCheckUpdates) : true,
      autoDownloadUpdates: Boolean(parsed.autoDownloadUpdates),
      receiveBetaUpdates: Boolean(parsed.receiveBetaUpdates),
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
        parsed.telemetryEnabled !== undefined ? Boolean(parsed.telemetryEnabled) : true,
    };
  } catch {
    return defaultMockSettings();
  }
}

export function saveMockSettings(next: MockSettingsState): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(MOCK_SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors in preview mode
  }
}

export function resolveMockLanguage(language: AppLanguage): ResolvedLocale {
  if (language === "zh-CN" || language === "en") return language;
  if (typeof navigator !== "undefined" && navigator.language.toLowerCase().startsWith("zh")) {
    return "zh-CN";
  }
  return "en";
}

export function toSettingsSnapshot(state: MockSettingsState): SettingsSnapshot {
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
    receiveBetaUpdates: state.receiveBetaUpdates,
    notifiedUpdateVersion: state.notifiedUpdateVersion,
    skippedUpdateVersion: state.skippedUpdateVersion,
    welcomeCloudGuideDismissed: state.welcomeCloudGuideDismissed,
    telemetryEnabled: state.telemetryEnabled,
  };
}

export function nextDefaultMockTitle(notes: Note[]): string {
  const existing = new Set(notes.map((n) => n.meta.title.toLowerCase()));
  let idx = 1;
  while (existing.has(`新便签 ${idx}`.toLowerCase())) {
    idx += 1;
  }
  return `新便签 ${idx}`;
}

export function getOrInitMockWindowState(windowLabel: string): MockWindowState {
  const notes = loadMockNotes();
  const noteMap = new Map(notes.map((n) => [n.meta.id, n]));
  const labelNoteId = windowLabel.startsWith("note-") ? windowLabel.slice("note-".length) : null;
  const resolveAnchorNote = (): Note =>
    (labelNoteId ? noteMap.get(labelNoteId) : undefined) ?? notes[0] ?? DEFAULT_MOCK_NOTE;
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
    state.groupId =
      state.tabIds.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null;
  }
  return state;
}

export function buildMockWindowTabsPayload(windowLabel: string): WindowTabsPayload {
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

export function notifyMockWindowTabs(payload: WindowTabsPayload): void {
  for (const listener of mockWindowTabsListeners) {
    listener(payload);
  }
}
