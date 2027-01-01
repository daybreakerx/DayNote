import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Note, WindowTabsPayload } from "../../types/note";
import { noteBridge, resetMockWindowStateForTests } from "./index";

const MOCK_STORAGE_KEY = "daynote.mock.notes";

function installMockWindow() {
  const storage = new Map<string, string>();
  const localStorage = {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => {
      storage.set(key, value);
    },
    removeItem: (key: string) => {
      storage.delete(key);
    },
    clear: () => {
      storage.clear();
    },
  };
  vi.stubGlobal("window", { localStorage });
  return { storage, localStorage };
}

function makeSeedNote(id: string, title: string): Note {
  const now = "2027-01-01T00:00:00.000Z";
  return {
    meta: {
      id,
      title,
      x: 100,
      y: 100,
      width: 340,
      height: 400,
      color: "yellow",
      pinned: false,
      collapsed: false,
      visible: true,
      dockEdge: null,
      createdAt: now,
      updatedAt: now,
    },
    content: `# ${title}\n`,
  };
}

describe("noteBridge mock window tab state", () => {
  beforeEach(() => {
    installMockWindow();
    resetMockWindowStateForTests();
  });

  afterEach(() => {
    resetMockWindowStateForTests();
    vi.unstubAllGlobals();
  });

  it("initializes cold mock window state before creating a tab so first createTabInWindow yields 2 tabs", async () => {
    const events: WindowTabsPayload[] = [];
    const unlisten = await noteBridge.subscribeWindowTabs((payload) => {
      events.push(payload);
    });

    const payload = await noteBridge.createTabInWindow("note-welcome-preview", "mint");

    expect(payload.tabs).toHaveLength(2);
    expect(payload.tabs[0]?.id).toBe("welcome-preview");
    expect(payload.tabs[1]?.id).toBe(payload.activeNote.meta.id);
    expect(payload.activeNote.meta.id).not.toBe("welcome-preview");
    expect(payload.activeNote.meta.color).toBe("mint");
    expect(payload.groupId).toBe("mock-group-note-welcome-preview");
    expect(events).toHaveLength(1);
    expect(events[0]?.tabs).toHaveLength(2);

    unlisten();
  });

  it("anchors cold window initialization to the note ID encoded in note-<id> labels", async () => {
    const seeded = [
      makeSeedNote("seed-first", "First Note"),
      makeSeedNote("seed-second", "Second Note"),
    ];
    window.localStorage.setItem(MOCK_STORAGE_KEY, JSON.stringify(seeded));

    const payload = await noteBridge.createTabInWindow("note-seed-second", "sky");

    expect(payload.tabs).toHaveLength(2);
    expect(payload.tabs[0]?.id).toBe("seed-second");
    expect(payload.tabs[1]?.id).toBe(payload.activeNote.meta.id);
    expect(payload.activeNote.meta.color).toBe("sky");
  });

  it("generates distinct IDs across back-to-back createTabInWindow calls in the same millisecond", async () => {
    const nowSpy = vi.spyOn(Date, "now").mockReturnValue(1_800_000_000_000);
    try {
      const first = await noteBridge.createTabInWindow("note-welcome-preview");
      const second = await noteBridge.createTabInWindow("note-welcome-preview");

      expect(first.tabs).toHaveLength(2);
      expect(second.tabs).toHaveLength(3);
      expect(new Set(second.tabs.map((t) => t.id)).size).toBe(3);
    } finally {
      nowSpy.mockRestore();
    }
  });

  it("promotes the newly created tab when visibleSlots is constrained on a cold window", async () => {
    const payload = await noteBridge.createTabInWindow("note-welcome-preview", "pink", 1);

    expect(payload.tabs).toHaveLength(2);
    expect(payload.tabs[0]?.id).toBe(payload.activeNote.meta.id);
    expect(payload.tabs[1]?.id).toBe("welcome-preview");
  });

  it("closes a tab and returns to single-tab state cleanly", async () => {
    const created = await noteBridge.createTabInWindow("note-welcome-preview");
    const newNoteId = created.activeNote.meta.id;

    const events: WindowTabsPayload[] = [];
    const unlisten = await noteBridge.subscribeWindowTabs((payload) => {
      events.push(payload);
    });

    await noteBridge.closeTabInWindow("note-welcome-preview", newNoteId);

    expect(events).toHaveLength(1);
    expect(events[0]?.tabs).toHaveLength(1);
    expect(events[0]?.tabs[0]?.id).toBe("welcome-preview");
    expect(events[0]?.groupId).toBeNull();

    unlisten();
  });

  it("falls back to the first note when note-<id> label references an unknown note ID", async () => {
    const seeded = [
      makeSeedNote("seed-first", "First Note"),
      makeSeedNote("seed-second", "Second Note"),
    ];
    window.localStorage.setItem(MOCK_STORAGE_KEY, JSON.stringify(seeded));

    const payload = await noteBridge.createTabInWindow("note-nonexistent", "lavender");

    expect(payload.tabs).toHaveLength(2);
    expect(payload.tabs[0]?.id).toBe("seed-first");
    expect(payload.tabs[1]?.id).toBe(payload.activeNote.meta.id);
  });

  it("handles non-positive and non-finite visibleSlots safely and persists both notes", async () => {
    const zeroSlot = await noteBridge.createTabInWindow("note-welcome-preview", "mint", 0);
    expect(zeroSlot.tabs).toHaveLength(2);
    expect(zeroSlot.tabs[0]?.id).toBe(zeroSlot.activeNote.meta.id);

    const nanSlot = await noteBridge.createTabInWindow(
      "note-welcome-preview",
      "sky",
      Number.NaN
    );
    expect(nanSlot.tabs).toHaveLength(3);
    expect(nanSlot.tabs[2]?.id).toBe(nanSlot.activeNote.meta.id);

    const persisted = JSON.parse(window.localStorage.getItem(MOCK_STORAGE_KEY) ?? "[]") as Note[];
    const persistedIds = new Set(persisted.map((n) => n.meta.id));
    expect(persistedIds.has("welcome-preview")).toBe(true);
    expect(persistedIds.has(zeroSlot.activeNote.meta.id)).toBe(true);
    expect(persistedIds.has(nanSlot.activeNote.meta.id)).toBe(true);
  });

  it("keeps active tab promotion consistent under concurrent createTabInWindow calls", async () => {
    const [first, second] = await Promise.all([
      noteBridge.createTabInWindow("note-welcome-preview", "mint", 2),
      noteBridge.createTabInWindow("note-welcome-preview", "sky", 2),
    ]);

    expect(first.tabs).toHaveLength(2);
    expect(second.tabs).toHaveLength(3);
    // With 2 visible slots, the second call sees first's activeNote as prevActive and keeps both in slots 0..1.
    expect(new Set(second.tabs.slice(0, 2).map((t) => t.id))).toEqual(
      new Set([first.activeNote.meta.id, second.activeNote.meta.id])
    );
  });

  it("initializes cold mock window state before patching in closeTabInWindow", async () => {
    const seeded = [
      makeSeedNote("seed-first", "First Note"),
      makeSeedNote("seed-second", "Second Note"),
    ];
    window.localStorage.setItem(MOCK_STORAGE_KEY, JSON.stringify(seeded));

    const events: WindowTabsPayload[] = [];
    const unlisten = await noteBridge.subscribeWindowTabs((payload) => {
      events.push(payload);
    });

    // Closing the sole tab on a cold window marks it hidden and does not emit a stale multi-tab event
    await noteBridge.closeTabInWindow("note-seed-second", "seed-second");
    expect(events).toHaveLength(0);

    const persisted = JSON.parse(window.localStorage.getItem(MOCK_STORAGE_KEY) ?? "[]") as Note[];
    expect(persisted.find((n) => n.meta.id === "seed-second")?.meta.visible).toBe(false);

    unlisten();
  });
});
