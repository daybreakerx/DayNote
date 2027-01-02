import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { loadMockNotes, mockInsertListeners, mockTargetListeners } from "./mockStorage";
import {
  CHEATSHEET_TARGET_CHANGED_EVENT,
  type CheatSheetTarget,
  INSERT_MARKDOWN_EVENT,
  type InsertMarkdownPayload,
  isTauriRuntime,
} from "./runtime";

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

  async subscribeTargetChanged(cb: (target: CheatSheetTarget | null) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<CheatSheetTarget | null>(CHEATSHEET_TARGET_CHANGED_EVENT, (event) =>
        cb(event.payload ?? null)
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

  async subscribeInsertMarkdown(cb: (payload: InsertMarkdownPayload) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<InsertMarkdownPayload>(INSERT_MARKDOWN_EVENT, (event) => cb(event.payload));
    }
    mockInsertListeners.add(cb);
    return () => {
      mockInsertListeners.delete(cb);
    };
  },
};
