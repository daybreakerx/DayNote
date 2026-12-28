import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { NoteColor, TabSummary } from "../../types/note";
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

export const notePopupBridge = {
  async show(request: ShowNotePopupRequest): Promise<void> {
    if (!isTauri()) return;
    await invoke("show_note_popup", { request });
  },

  async hide(): Promise<void> {
    if (!isTauri()) return;
    await invoke("hide_note_popup");
  },

  async resizeHeight(height: number): Promise<void> {
    if (!isTauri()) return;
    await invoke("resize_note_popup", { height });
  },

  async getState(): Promise<NotePopupStatePayload | null> {
    if (!isTauri()) return null;
    return invoke<NotePopupStatePayload | null>("get_note_popup_state");
  },

  async emitAction(ownerLabel: string, action: NotePopupAction): Promise<void> {
    if (!isTauri()) return;
    await invoke("emit_note_popup_action", { ownerLabel, action });
  },

  subscribeState(
    callback: (payload: NotePopupStatePayload) => void
  ): Promise<() => void> {
    if (!isTauri()) return Promise.resolve(() => {});
    return listen<NotePopupStatePayload>(NOTE_POPUP_STATE_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },

  subscribeAction(
    callback: (action: NotePopupAction) => void
  ): Promise<() => void> {
    if (!isTauri()) return Promise.resolve(() => {});
    return listen<NotePopupAction>(NOTE_POPUP_ACTION_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },

  subscribeClosed(
    callback: (payload: NotePopupClosedPayload) => void
  ): Promise<() => void> {
    if (!isTauri()) return Promise.resolve(() => {});
    return listen<NotePopupClosedPayload>(NOTE_POPUP_CLOSED_EVENT, (event) => {
      if (event.payload) callback(event.payload);
    });
  },
};
