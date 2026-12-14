import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import type {
  CreateNoteInput,
  DockEdge,
  DockStatePayload,
  Note,
  NotePatch,
} from "../../types/note";
import type { UpdateStatusPayload } from "../../types/updater";

export interface WindowBootstrapPayload {
  note: Note;
  dockState: DockStatePayload;
}

declare global {
  interface Window {
    __DAYNOTE_BOOTSTRAP__?: WindowBootstrapPayload | null;
  }
}

export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_STORAGE_KEY = "daynote.mock.notes";
const BOOTSTRAP_CONSUMED_KEY = "daynote.bootstrap.consumed";
const DOCK_STATE_EVENT = "daynote://dock-state";
const UPDATER_STATE_EVENT = "daynote://updater-state";

// Module-scoped cache so React 19 <StrictMode> double-invocations of useState initializers
// within the same document lifecycle receive the exact same consumed payload, while a true
// reload (F5 / Ctrl+R) resets this module variable and falls back to `sessionStorage`.
let cachedBootstrap: WindowBootstrapPayload | null | undefined;

const DEFAULT_MOCK_NOTE: Note = {
  meta: {
    id: "welcome-preview",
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
    "- [ ] 试试点击前面的复选框勾选待办\n" +
    "- [x] 本地 `.md` 文件自动实时保存\n" +
    "- [ ] 拖到屏幕左/右/上边缘可贴边隐藏，鼠标靠近即滑出\n" +
    "- [ ] 试试 *斜体*、~~删除线~~ 与 [链接](https://tauri.app)\n\n" +
    "> 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n",
};

function loadMockNotes(): Note[] {
  if (typeof window === "undefined") return [DEFAULT_MOCK_NOTE];
  try {
    const raw = window.localStorage.getItem(MOCK_STORAGE_KEY);
    if (!raw) return [DEFAULT_MOCK_NOTE];
    const parsed = JSON.parse(raw) as Note[];
    return parsed.length > 0 ? parsed : [DEFAULT_MOCK_NOTE];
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

  async getNote(id: string): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("get_note", { id });
    }
    const notes = loadMockNotes();
    return notes.find((n) => n.meta.id === id) ?? notes[0];
  },

  async createNote(input?: CreateNoteInput): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("create_note", { input: input ?? null });
    }
    const notes = loadMockNotes();
    const now = new Date().toISOString();
    const note: Note = {
      meta: {
        id: `mock-${Date.now()}`,
        x: input?.x ?? 140,
        y: input?.y ?? 140,
        width: input?.width ?? 320,
        height: input?.height ?? 360,
        color: input?.color ?? "yellow",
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

  async patchNote(id: string, patch: NotePatch): Promise<Note> {
    if (isTauriRuntime()) {
      return invoke<Note>("patch_note", { id, patch });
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

  async hideDockedNote(id: string): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke<void>("hide_docked_note", { id });
  },

  async notifyNoteActivity(
    id: string,
    typing: boolean,
    holdOpen?: boolean
  ): Promise<void> {
    if (!isTauriRuntime()) return;
    await invoke<void>("notify_note_activity", {
      id,
      typing,
      holdOpen: holdOpen ?? null,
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
    };
  },

  async subscribeDockState(
    noteId: string,
    onState: (payload: DockStatePayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const unlisten = await listen<DockStatePayload>(DOCK_STATE_EVENT, (event) => {
      if (event.payload.noteId === noteId) {
        onState(event.payload);
      }
    });
    return unlisten;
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
};

function createMockAvailableStatus(): UpdateStatusPayload {
  return {
    status: "available",
    currentVersion: "0.1.0",
    version: "0.2.0",
    date: new Date().toISOString(),
    body: "- 新增软件内一键检查与更新功能\n- 便签主色优化为图标奶油米黄底色",
  };
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

export const updaterBridge = {
  async getStatus(): Promise<UpdateStatusPayload> {
    if (isTauriRuntime()) {
      return invoke<UpdateStatusPayload>("get_update_status");
    }
    return createMockAvailableStatus();
  },

  async checkForUpdates(): Promise<UpdateStatusPayload> {
    if (isTauriRuntime()) {
      return invoke<UpdateStatusPayload>("check_for_updates");
    }
    await delay(450);
    return createMockAvailableStatus();
  },

  async installUpdate(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("install_available_update");
      return;
    }
    await delay(300);
  },

  async subscribeStatus(
    onStatus: (payload: UpdateStatusPayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const unlisten = await listen<UpdateStatusPayload>(
      UPDATER_STATE_EVENT,
      (event) => onStatus(event.payload)
    );
    return unlisten;
  },

  async closeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_updater_window");
    }
  },
};
