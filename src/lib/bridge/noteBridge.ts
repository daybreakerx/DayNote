import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import type {
  CreateNoteInput,
  DockEdge,
  DockStatePayload,
  MergePreviewPayload,
  Note,
  NoteColor,
  NotePatch,
  NoteUpdatedPayload,
  WindowTabsPayload,
} from "../../types/note";
import { clearBlobUrlCache } from "../resolveImageSrc";
import {
  BOOTSTRAP_CONSUMED_KEY,
  buildMockWindowTabsPayload,
  DEFAULT_MOCK_NOTE,
  getOrInitMockWindowState,
  loadMockNotes,
  loadMockSettings,
  mockImageStore,
  mockMergePreviewListeners,
  mockWindowTabsListeners,
  nextDefaultMockTitle,
  nextMockNoteIdSeq,
  notifyMockWindowTabs,
  promoteMockTabIntoVisibleSlots,
  saveMockNotes,
} from "./mockStorage";
import {
  clearImageDataUrlCache,
  DOCK_STATE_EVENT,
  getImageDataUrlCache,
  isTauriRuntime,
  MERGE_PREVIEW_EVENT,
  NOTE_UPDATED_EVENT,
  setImageDataUrlCache,
  WINDOW_CLOSE_FLUSH_EVENT,
  WINDOW_TABS_CHANGED_EVENT,
  type WindowBootstrapPayload,
} from "./runtime";

// Module-scoped cache so React 19 <StrictMode> double-invocations of useState initializers
// within the same document lifecycle receive the exact same consumed payload, while a true
// reload (F5 / Ctrl+R) resets this module variable and falls back to `sessionStorage`.
let cachedBootstrap: WindowBootstrapPayload | null | undefined;

export const noteBridge = {
  /**
   * Synchronously consumes the one-time bootstrap payload injected by Rust `initialization_script`.
   * Safe under React 19 `<StrictMode>` via module-level caching, while `sessionStorage` ensures
   * a manual page reload (F5 / Ctrl+R) skips the stale snapshot and fetches fresh disk state.
   */
  consumeBootstrap(expectedNoteId: string | null): WindowBootstrapPayload | null {
    if (typeof window === "undefined" || !isTauriRuntime()) return null;
    if (cachedBootstrap !== undefined) {
      if (cachedBootstrap && expectedNoteId && cachedBootstrap.note.meta.id !== expectedNoteId) {
        return null;
      }
      return cachedBootstrap;
    }

    const payload = window.__DAYNOTE_BOOTSTRAP__;
    delete window.__DAYNOTE_BOOTSTRAP__;

    if (!payload?.note?.meta?.id) {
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

  async createNote(input?: CreateNoteInput, options?: { openWindow?: boolean }): Promise<Note> {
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
        id: `mock-${Date.now()}-${nextMockNoteIdSeq()}`,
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
      notes.some((n) => n.meta.id !== id && n.meta.title.toLowerCase() === trimmed.toLowerCase())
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

  async patchNote(id: string, patch: NotePatch, saveSeq?: number): Promise<Note> {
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
      if (event.payload.windowLabel === idOrLabel || event.payload.noteId === idOrLabel) {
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
      promoteMockTabIntoVisibleSlots(state.tabIds, prevActive, created.meta.id, visibleSlots);
    }
    state.activeNoteId = created.meta.id;
    state.groupId =
      state.tabIds.length >= 2 ? (state.groupId ?? `mock-group-${windowLabel}`) : null;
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
        promoteMockTabIntoVisibleSlots(state.tabIds, prevActive, noteId, visibleSlots);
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
      state.tabIds.includes(n.meta.id) ? { ...n, meta: { ...n.meta, visible: false } } : n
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

  async subscribeWindowCloseFlush(cb: (token: number) => void): Promise<() => void> {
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

  async subscribeWindowTabs(cb: (payload: WindowTabsPayload) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<WindowTabsPayload>(WINDOW_TABS_CHANGED_EVENT, (event) => cb(event.payload));
    }
    mockWindowTabsListeners.add(cb);
    return () => {
      mockWindowTabsListeners.delete(cb);
    };
  },

  async subscribeMergePreview(cb: (payload: MergePreviewPayload) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      return listen<MergePreviewPayload>(MERGE_PREVIEW_EVENT, (event) => cb(event.payload));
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

  async openOrCreateWikilink(title: string, anchorNoteId?: string): Promise<Note> {
    const trimmed = title.trim();
    if (isTauriRuntime()) {
      return invoke<Note>("open_or_create_note_by_title", {
        title: trimmed,
        anchorNoteId: anchorNoteId ?? null,
      });
    }
    const notes = loadMockNotes();
    const existing = notes.find((n) => n.meta.title.toLowerCase() === trimmed.toLowerCase());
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
    clearImageDataUrlCache();
    clearBlobUrlCache();
  },
};
