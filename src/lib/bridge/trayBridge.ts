import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Note } from "../../types/note";
import type { TrayNoteStatus, TrayNoteSummary, TraySnapshot } from "../../types/settings";
import { shouldShowAboutUpdateDot } from "../../types/updater";
import { loadMockNotes, loadMockSettings, saveMockNotes } from "./mockStorage";
import { noteBridge } from "./noteBridge";
import { isTauriRuntime, TRAY_PREVIEW_EVENT, TRAY_REFRESH_EVENT } from "./runtime";
import { updaterBridge } from "./updaterBridge";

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
      hasUpdate: shouldShowAboutUpdateDot(mockUpdater, mockSettings.skippedUpdateVersion),
      updateReady: mockUpdater.status === "readyToInstall",
      notes: summaries,
      hiddenNotes,
    };
  },

  async subscribeRefresh(onRefresh: (snapshot: TraySnapshot) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<TraySnapshot>(TRAY_REFRESH_EVENT, (event) => onRefresh(event.payload));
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

  async subscribePreview(onPreview: (summary: TrayNoteSummary) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<TrayNoteSummary>(TRAY_PREVIEW_EVENT, (event) => onPreview(event.payload));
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
