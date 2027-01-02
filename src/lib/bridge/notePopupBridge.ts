import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { NOTE_COLORS, type NoteColor, type TabSummary } from "../../types/note";
import type { StickySyncAlert } from "../syncAlert";

export const NOTE_POPUP_STATE_EVENT = "daynote://note-popup-state";
export const NOTE_POPUP_ACTION_EVENT = "daynote://note-popup-action";
export const NOTE_POPUP_CLOSED_EVENT = "daynote://note-popup-closed";

export type NotePopupKind =
  | "more-menu"
  | "overflow-tabs"
  | "sync-alert"
  | "welcome-guide";

export interface WelcomeGuidePopupPayload {
  color: NoteColor;
}

export interface MoreMenuPopupPayload {
  noteId: string;
  color: NoteColor;
  isMultiTab: boolean;
  collapsed: boolean;
  newNoteTabShortcut: string;
  cheatSheetShortcut: string;
}

export interface OverflowTabsPopupPayload {
  color: NoteColor;
  tabs: Array<{ tab: TabSummary; slotNumber: number }>;
  newNoteTabShortcut: string;
}

export interface SyncAlertPopupPayload {
  color: NoteColor;
  alert: StickySyncAlert;
}

export interface ShowNotePopupRequest {
  kind: NotePopupKind;
  anchorX: number;
  anchorY: number;
  anchorWidth: number;
  anchorHeight: number;
  align: "start" | "center" | "end";
  width: number;
  height: number;
  focus: boolean;
  payload:
    | MoreMenuPopupPayload
    | OverflowTabsPopupPayload
    | SyncAlertPopupPayload
    | WelcomeGuidePopupPayload;
}

export interface NotePopupStatePayload {
  ownerLabel: string;
  kind: NotePopupKind;
  focus: boolean;
  payload:
    | MoreMenuPopupPayload
    | OverflowTabsPopupPayload
    | SyncAlertPopupPayload
    | WelcomeGuidePopupPayload;
}

export type NotePopupAction =
  | { type: "change-color"; color: NoteColor }
  | { type: "rename" }
  | { type: "new-tab" }
  | { type: "toggle-collapse" }
  | { type: "detach-tab"; noteId: string }
  | { type: "merge-all" }
  | { type: "open-cheatsheet" }
  | { type: "open-settings" }
  | { type: "delete-note"; noteId: string }
  | { type: "switch-tab"; noteId: string }
  | { type: "close-tab"; noteId: string }
  | { type: "sync-alert-primary"; action: "open_account" | "retry_sync" }
  | { type: "sync-alert-dismiss"; alertKey: string }
  | { type: "welcome-guide-login" }
  | { type: "welcome-guide-dismiss" }
  | { type: "popup-hover-enter" }
  | { type: "popup-hover-leave" };

export interface NotePopupClosedPayload {
  ownerLabel: string;
  kind: NotePopupKind | null;
}

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_OWNER_LABEL = "note-mock-1";
const MOCK_NOTE_COLORS = new Set<string>(NOTE_COLORS);

function normalizeMockKind(raw: string | null): NotePopupKind | null {
  const value = (raw ?? "").trim().toLowerCase().replace(/_/g, "-");
  switch (value) {
    case "more-menu":
    case "overflow-tabs":
    case "sync-alert":
    case "welcome-guide":
      return value;
    default:
      return null;
  }
}

function resolveMockColor(params: URLSearchParams): NoteColor {
  const colorParam = (params.get("color") ?? "").trim().toLowerCase();
  if (MOCK_NOTE_COLORS.has(colorParam)) {
    return colorParam as NoteColor;
  }
  const themeParam = (params.get("theme") ?? "").trim().toLowerCase();
  return themeParam === "dark" ? "graphite" : "yellow";
}

function isEnglishMockLocale(params: URLSearchParams): boolean {
  const langParam = (params.get("lang") ?? "").trim().toLowerCase();
  if (langParam.startsWith("en")) return true;
  if (langParam.startsWith("zh")) return false;
  if (typeof navigator !== "undefined") {
    const navLang = (navigator.language || "").toLowerCase();
    if (navLang && !navLang.startsWith("zh")) return true;
  }
  return false;
}

export function parseMockNotePopupWidth(search: string): number | null {
  try {
    const raw = new URLSearchParams(search).get("width");
    if (!raw) return null;
    const parsed = Number.parseInt(raw, 10);
    if (!Number.isFinite(parsed)) return null;
    return Math.min(480, Math.max(160, parsed));
  } catch {
    return null;
  }
}

export function resolveMockNotePopupState(
  search: string
): NotePopupStatePayload | null {
  let params: URLSearchParams;
  try {
    params = new URLSearchParams(search);
  } catch {
    return null;
  }

  const kind = normalizeMockKind(params.get("mockKind"));
  if (!kind) return null;

  const color = resolveMockColor(params);
  const en = isEnglishMockLocale(params);

  if (kind === "more-menu") {
    const multiTabParam = (params.get("multiTab") ?? "").trim().toLowerCase();
    const isMultiTab = multiTabParam !== "false" && multiTabParam !== "0";
    return {
      ownerLabel: MOCK_OWNER_LABEL,
      kind: "more-menu",
      focus: true,
      payload: {
        noteId: "mock-note-1",
        color,
        isMultiTab,
        collapsed: true,
        newNoteTabShortcut: "Ctrl+T",
        cheatSheetShortcut: "Ctrl+/",
      },
    };
  }

  if (kind === "welcome-guide") {
    return {
      ownerLabel: MOCK_OWNER_LABEL,
      kind: "welcome-guide",
      focus: false,
      payload: { color },
    };
  }

  if (kind === "sync-alert") {
    return {
      ownerLabel: MOCK_OWNER_LABEL,
      kind: "sync-alert",
      focus: false,
      payload: {
        color,
        alert: en
          ? {
              kind: "auth_expired",
              alertKey: "auth_expired:mock",
              title: "Sign-in expired",
              description:
                "Your cloud session has expired and sync has stopped. Please sign in again.",
              primaryActionLabel: "Sign in again",
              primaryAction: "open_account",
            }
          : {
              kind: "auth_expired",
              alertKey: "auth_expired:mock",
              title: "登录凭据已失效",
              description: "当前账号的登录状态已失效，云同步已停止，请重新登录。",
              primaryActionLabel: "重新登录",
              primaryAction: "open_account",
            },
      },
    };
  }

  return {
    ownerLabel: MOCK_OWNER_LABEL,
    kind: "overflow-tabs",
    focus: false,
    payload: {
      color,
      tabs: [
        {
          tab: {
            id: "mock-tab-2",
            title: en ? "Weekly Sprint Plan" : "周报与迭代计划",
            color: "sky",
          },
          slotNumber: 2,
        },
        {
          tab: {
            id: "mock-tab-3",
            title: en
              ? "Design Review Notes With Extra Long Overflow Title"
              : "产品设计评审记录（超长标题省略校验）",
            color: "mint",
          },
          slotNumber: 3,
        },
        {
          tab: {
            id: "mock-tab-4",
            title: en ? "Release Checklist" : "发布会待办清单",
            color: "pink",
          },
          slotNumber: 4,
        },
      ],
      newNoteTabShortcut: "Ctrl+T",
    },
  };
}

let mockState: NotePopupStatePayload | null = null;
let mockResolvedSearch: string | null = null;
let mockHeight: number | null = null;
const mockStateListeners = new Set<(payload: NotePopupStatePayload) => void>();
const mockActionListeners = new Set<(action: NotePopupAction) => void>();
const mockClosedListeners = new Set<(payload: NotePopupClosedPayload) => void>();
const mockResizeListeners = new Set<(height: number) => void>();

function readCurrentSearch(): string {
  if (typeof window === "undefined") return "";
  return window.location.search;
}

function ensureMockState(): NotePopupStatePayload | null {
  const search = readCurrentSearch();
  if (mockResolvedSearch !== search) {
    mockResolvedSearch = search;
    mockState = resolveMockNotePopupState(search);
  }
  return mockState;
}

function setMockState(next: NotePopupStatePayload): void {
  mockState = next;
  for (const listener of mockStateListeners) {
    listener(next);
  }
}

export function resetMockNotePopupStateForTests(): void {
  mockState = null;
  mockResolvedSearch = null;
  mockHeight = null;
  mockStateListeners.clear();
  mockActionListeners.clear();
  mockClosedListeners.clear();
  mockResizeListeners.clear();
}

export const notePopupBridge = {
  async show(request: ShowNotePopupRequest): Promise<void> {
    if (!isTauri()) {
      mockResolvedSearch = readCurrentSearch();
      setMockState({
        ownerLabel: MOCK_OWNER_LABEL,
        kind: request.kind,
        focus: request.focus,
        payload: request.payload,
      });
      return;
    }
    await invoke("show_note_popup", { request });
  },

  async hide(): Promise<void> {
    if (!isTauri()) {
      const current = ensureMockState();
      const closedPayload: NotePopupClosedPayload = {
        ownerLabel: current?.ownerLabel ?? MOCK_OWNER_LABEL,
        kind: current?.kind ?? null,
      };
      for (const listener of mockClosedListeners) {
        listener(closedPayload);
      }
      return;
    }
    await invoke("hide_note_popup");
  },

  async resizeHeight(height: number): Promise<void> {
    if (!isTauri()) {
      mockHeight = height;
      for (const listener of mockResizeListeners) {
        listener(height);
      }
      return;
    }
    await invoke("resize_note_popup", { height });
  },

  async getState(): Promise<NotePopupStatePayload | null> {
    if (!isTauri()) return ensureMockState();
    return invoke<NotePopupStatePayload | null>("get_note_popup_state");
  },

  async emitAction(ownerLabel: string, action: NotePopupAction): Promise<void> {
    if (!isTauri()) {
      for (const listener of mockActionListeners) {
        listener(action);
      }
      const current = ensureMockState();
      if (!current) return;
      if (action.type === "change-color") {
        setMockState({
          ...current,
          payload: { ...current.payload, color: action.color },
        });
      } else if (
        action.type === "close-tab" &&
        current.kind === "overflow-tabs"
      ) {
        const payload = current.payload as OverflowTabsPopupPayload;
        setMockState({
          ...current,
          payload: {
            ...payload,
            tabs: payload.tabs.filter(({ tab }) => tab.id !== action.noteId),
          },
        });
      }
      return;
    }
    await invoke("emit_note_popup_action", { ownerLabel, action });
  },

  subscribeState(
    callback: (payload: NotePopupStatePayload) => void
  ): Promise<() => void> {
    if (!isTauri()) {
      mockStateListeners.add(callback);
      return Promise.resolve(() => {
        mockStateListeners.delete(callback);
      });
    }
    return listen<NotePopupStatePayload>(NOTE_POPUP_STATE_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },

  subscribeAction(
    callback: (action: NotePopupAction) => void
  ): Promise<() => void> {
    if (!isTauri()) {
      mockActionListeners.add(callback);
      return Promise.resolve(() => {
        mockActionListeners.delete(callback);
      });
    }
    return listen<NotePopupAction>(NOTE_POPUP_ACTION_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },

  subscribeClosed(
    callback: (payload: NotePopupClosedPayload) => void
  ): Promise<() => void> {
    if (!isTauri()) {
      mockClosedListeners.add(callback);
      return Promise.resolve(() => {
        mockClosedListeners.delete(callback);
      });
    }
    return listen<NotePopupClosedPayload>(NOTE_POPUP_CLOSED_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },

  subscribeMockResize(callback: (height: number) => void): () => void {
    if (isTauri()) return () => {};
    mockResizeListeners.add(callback);
    if (mockHeight !== null) {
      callback(mockHeight);
    }
    return () => {
      mockResizeListeners.delete(callback);
    };
  },
};
