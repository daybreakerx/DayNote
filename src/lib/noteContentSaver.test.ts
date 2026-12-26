import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NoteContentSaver } from "./noteContentSaver";

function deferred<T = unknown>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/**
 * Simulates the Rust `patch_note` monotonic saveSeq high-water guard: a write only
 * mutates "disk" when its seq is strictly newer than the last applied seq.
 */
function createHarness(writeImpl?: (seq: number, d: ReturnType<typeof deferred>) => void) {
  const pendingCalls: Array<{
    noteId: string;
    content: string;
    seq: number;
    d: ReturnType<typeof deferred>;
  }> = [];
  const disk: Record<string, string> = {};
  const lastSeq: Record<string, number> = {};
  const dirtyCalls: Array<{ noteId: string; dirty: boolean }> = [];
  const errors: unknown[] = [];
  let cloudFlushes = 0;

  const saver = new NoteContentSaver({
    debounceMs: 300,
    retryDelayMs: 0,
    writeContent: (noteId, content, seq) => {
      const d = deferred();
      pendingCalls.push({ noteId, content, seq, d });
      d.promise.then(
        () => {
          if (seq > (lastSeq[noteId] ?? 0)) {
            lastSeq[noteId] = seq;
            disk[noteId] = content;
          }
        },
        () => {}
      );
      if (writeImpl) writeImpl(seq, d);
      return d.promise;
    },
    setEditingDirty: (noteId, dirty) => {
      dirtyCalls.push({ noteId, dirty });
    },
    flushCloudSync: () => {
      cloudFlushes++;
    },
    onSaveError: (_noteId, err) => {
      errors.push(err);
    },
  });

  return {
    saver,
    pendingCalls,
    disk,
    dirtyCalls,
    errors,
    cloudFlushes: () => cloudFlushes,
  };
}

describe("NoteContentSaver (monotonic saveSeq + tracked backups)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("debounces and emits ordered dirty true/false transitions", async () => {
    const h = createHarness();
    h.saver.schedule("n1", "hello");
    await vi.advanceTimersByTimeAsync(0);
    expect(h.dirtyCalls).toEqual([{ noteId: "n1", dirty: true }]);
    expect(h.saver.getPendingContent("n1")).toBe("hello");

    await vi.advanceTimersByTimeAsync(300);
    expect(h.pendingCalls).toHaveLength(1);
    // Still pending while write is in flight
    expect(h.saver.getPendingContent("n1")).toBe("hello");

    h.pendingCalls[0]!.d.resolve(undefined);
    await vi.advanceTimersByTimeAsync(0);
    expect(h.saver.getPendingContent("n1")).toBeNull();
    expect(h.disk.n1).toBe("hello");
    expect(h.dirtyCalls).toEqual([
      { noteId: "n1", dirty: true },
      { noteId: "n1", dirty: false },
    ]);
  });

  it("flushes immediately without waiting for an older in-flight write, and stale late writes cannot regress disk", async () => {
    const h = createHarness();
    h.saver.schedule("n1", "v1");
    await vi.advanceTimersByTimeAsync(300); // v1 write now in flight
    expect(h.pendingCalls).toHaveLength(1);

    h.saver.schedule("n1", "v2");
    const flushPromise = h.saver.flushAll(true);
    // v2 IPC dispatched synchronously in the same tick, even while v1 is in flight
    expect(h.pendingCalls.map((c) => c.content)).toEqual(["v1", "v2"]);

    // Newer v2 finishes FIRST, then older v1 finishes LATE
    h.pendingCalls[1]!.d.resolve(undefined);
    await vi.advanceTimersByTimeAsync(0);
    h.pendingCalls[0]!.d.resolve(undefined);
    expect(await flushPromise).toBe(true);
    await vi.advanceTimersByTimeAsync(0);

    expect(h.disk.n1).toBe("v2");
    expect(h.saver.getPendingContent("n1")).toBeNull();
    expect(h.dirtyCalls.at(-1)).toEqual({ noteId: "n1", dirty: false });
    expect(h.cloudFlushes()).toBeGreaterThan(0);
  });

  it("retains failed writes and retries on explicit flush without retry storms", async () => {
    const h = createHarness((_seq, d) => {
      queueMicrotask(() => d.reject(new Error("file locked")));
    });
    h.saver.schedule("n1", "draft");
    const p = h.saver.flushAll(true);
    await vi.advanceTimersByTimeAsync(10000);

    expect(await p).toBe(false);
    // Bounded 3 attempts, no endless loop over 10s
    expect(h.pendingCalls).toHaveLength(3);
    expect(h.saver.getPendingContent("n1")).toBe("draft");
    expect(h.dirtyCalls.at(-1)).toEqual({ noteId: "n1", dirty: true });
  });

  it("flushAll waits for in-flight conflict backups and never flushes backup buffer to original note", async () => {
    const h = createHarness();
    h.saver.schedule("A", "local-U");
    const copyGate = deferred();
    let copyContent = "";
    const backupPromise = h.saver.runConflictBackup("A", async (content) => {
      copyContent = content;
      await copyGate.promise;
    });

    const flushPromise = h.saver.flushAll(true);
    await vi.advanceTimersByTimeAsync(0);
    // Neither original-note write nor early close completion while backup is pending
    expect(h.pendingCalls).toHaveLength(0);
    expect(h.dirtyCalls.at(-1)).toEqual({ noteId: "A", dirty: true });

    copyGate.resolve(undefined);
    const result = await backupPromise;
    expect(result.backedUp).toBe(true);
    expect(copyContent).toBe("local-U");
    expect(await flushPromise).toBe(true);
    expect(h.pendingCalls).toHaveLength(0);
    expect(h.dirtyCalls.at(-1)).toEqual({ noteId: "A", dirty: false });
  });

  it("restores failed backup with fresh seq and preserves newer keystrokes during backup", async () => {
    const h = createHarness();
    h.saver.schedule("A", "U1");
    const failBackup = h.saver.runConflictBackup("A", async () => {
      throw new Error("title collision");
    });
    const r1 = await failBackup;
    expect(r1.backedUp).toBe(false);
    expect(r1.restored).toBe(true);
    expect(h.saver.getPendingContent("A")).toBe("U1");

    // After restore debounce, U1 is written with higher seq to overwrite remote R1
    await vi.advanceTimersByTimeAsync(300);
    expect(h.pendingCalls.length).toBe(1);
    h.pendingCalls[0]!.d.resolve(undefined);
    await vi.advanceTimersByTimeAsync(0);
    expect(h.disk.A).toBe("U1");

    // Newer keystrokes during backup take precedence over restored older content
    h.saver.schedule("A", "old");
    h.saver.runConflictBackup("A", async () => {
      throw new Error("fail again");
    });
    h.saver.schedule("A", "newer");
    await vi.advanceTimersByTimeAsync(10);
    expect(h.saver.getPendingContent("A")).toBe("newer");
  });

  it("dispose during an unfinished backup safety-writes backup content directly", async () => {
    const h = createHarness();
    h.saver.schedule("A", "safety-U");
    const neverResolvingCopy = deferred();
    void h.saver.runConflictBackup("A", async () => {
      await neverResolvingCopy.promise;
    });
    // Backup stuck before createCopy IPC reached disk; WebView is about to die
    h.saver.dispose();
    // Fallback direct write was dispatched synchronously
    expect(h.pendingCalls.map((c) => c.content)).toContain("safety-U");
    for (const call of h.pendingCalls) call.d.resolve(undefined);
    await vi.advanceTimersByTimeAsync(0);
    expect(h.disk.A).toBe("safety-U");
    // Backend WindowEvent::Destroyed clears remaining dirty claims authoritatively.
  });

  it("does not clobber newer pending when older in-flight write resolves last", async () => {
    const h = createHarness();
    h.saver.schedule("n1", "first");
    await vi.advanceTimersByTimeAsync(300);
    h.saver.schedule("n1", "second");
    // Resolve first write while second pending exists
    h.pendingCalls[0]!.d.resolve(undefined);
    await vi.advanceTimersByTimeAsync(0);
    expect(h.saver.getPendingContent("n1")).toBe("second");
    expect(h.dirtyCalls.at(-1)).toEqual({ noteId: "n1", dirty: true });
  });

  it("retry after failed write dispatches fresh seq and persists once lock clears", async () => {
    let fail = true;
    const h = createHarness((_seq, d) => {
      if (fail) queueMicrotask(() => d.reject(new Error("locked")));
      else queueMicrotask(() => d.resolve(undefined));
    });
    h.saver.schedule("n1", "content-v1");
    expect(await h.saver.flushAll(true)).toBe(false);
    expect(h.saver.getPendingContent("n1")).toBe("content-v1");

    fail = false;
    expect(await h.saver.flushAll(true)).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(h.disk.n1).toBe("content-v1");
  });

  it("blocks writes to original note while runConflictBackup is in flight (DN-P3-28)", async () => {
    const writes: Array<{ noteId: string; content: string }> = [];
    let releaseBackup!: () => void;
    const backupGate = new Promise<void>((resolve) => {
      releaseBackup = resolve;
    });
    const saver = new NoteContentSaver({
      writeContent: async (noteId, content) => {
        writes.push({ noteId, content });
      },
      setEditingDirty: () => {},
      flushCloudSync: () => {},
      debounceMs: 300,
    });

    saver.schedule("n1", "draft-before-conflict");
    const backupPromise = saver.runConflictBackup("n1", async () => {
      await backupGate;
    });

    // User keeps typing while conflict copy creation is still in flight.
    saver.schedule("n1", "typed-during-backup");
    await vi.advanceTimersByTimeAsync(1000);
    saver.flush("n1");
    expect(writes).toHaveLength(0);

    // Once backup settles, pending edits can flush cleanly.
    releaseBackup();
    const res = await backupPromise;
    expect(res.backedUp).toBe(true);
    expect(res.hasNewerPending).toBe(true);

    await vi.advanceTimersByTimeAsync(350);
    expect(writes).toEqual([{ noteId: "n1", content: "typed-during-backup" }]);
  });

  it("preserves newer keystrokes with higher saveSeq on dispose() during in-flight backup", () => {
    const writes: Array<{ noteId: string; content: string; seq: number }> = [];
    const saver = new NoteContentSaver({
      writeContent: async (noteId, content, seq) => {
        writes.push({ noteId, content, seq });
      },
      setEditingDirty: () => {},
      flushCloudSync: () => {},
      debounceMs: 300,
    });

    saver.schedule("n1", "older-backup-draft");
    void saver.runConflictBackup("n1", () => new Promise(() => {}));
    saver.schedule("n1", "newer-typed-during-backup");

    saver.dispose();

    expect(writes).toHaveLength(2);
    expect(writes[0]?.content).toBe("older-backup-draft");
    expect(writes[1]?.content).toBe("newer-typed-during-backup");
    expect(writes[1]!.seq).toBeGreaterThan(writes[0]!.seq);
  });
});
