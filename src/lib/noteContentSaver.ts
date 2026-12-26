export interface NoteContentSaverOptions {
  writeContent: (
    noteId: string,
    content: string,
    saveSeq: number
  ) => Promise<unknown>;
  setEditingDirty: (noteId: string, dirty: boolean) => Promise<void> | void;
  flushCloudSync: () => void;
  onSaveError?: (noteId: string, error: unknown) => void;
  onSaveSuccess?: (noteId: string) => void;
  debounceMs?: number;
  retryDelayMs?: number;
}

interface PendingEntry {
  content: string;
  timer: ReturnType<typeof setTimeout> | null;
  urgentCloud: boolean;
}

interface BackupResult {
  backedUp: boolean;
  hasNewerPending: boolean;
  restored: boolean;
}

interface BackupTask {
  content: string;
  promise: Promise<BackupResult>;
  fallbackSent: boolean;
}

interface NoteState {
  pending: PendingEntry | null;
  inFlightWrites: Set<Promise<void>>;
  backups: Map<number, BackupTask>;
  dirtyChain: Promise<void>;
  lastDirtyQueued: boolean;
  generation: number;
}

/**
 * Per-note editor buffer manager built on monotonic saveSeq disk writes:
 * - Rust ignores writes whose saveSeq is not newer than the last applied seq for
 *   that note, so any write can be dispatched IMMEDIATELY (even overlapping an
 *   earlier in-flight write or a closing WebView) without risking stale overwrites.
 * - A pending entry stays pending (and dirty on the backend) until its own write
 *   resolves; failures keep the buffer without automatic retry storms.
 * - Conflict backups are tracked inside the manager: flushAll awaits them, and
 *   dispose() sends a direct safety write of any backup-held buffer to the note.
 */
export class NoteContentSaver {
  private readonly notes = new Map<string, NoteState>();
  private readonly debounceMs: number;
  private readonly retryDelayMs: number;
  private seq = 0;
  private disposed = false;

  constructor(private readonly options: NoteContentSaverOptions) {
    this.debounceMs = options.debounceMs ?? 300;
    this.retryDelayMs = options.retryDelayMs ?? 150;
  }

  schedule(
    noteId: string,
    content: string,
    opts?: { urgentCloud?: boolean }
  ): void {
    const state = this.getOrCreate(noteId);
    const prevUrgent = state.pending?.urgentCloud ?? false;
    if (state.pending?.timer) clearTimeout(state.pending.timer);

    const entry: PendingEntry = {
      content,
      timer: null,
      urgentCloud: prevUrgent || Boolean(opts?.urgentCloud),
    };
    state.pending = entry;
    // While a conflict backup is in flight for this note, hold new keystrokes in
    // `state.pending` without writing them back to the original note until backup settles.
    if (state.backups.size === 0) {
      this.armTimer(noteId, state, entry);
    }
    this.syncDirty(noteId, state);
  }

  flush(noteId: string, cloudAfter = false): void {
    const state = this.notes.get(noteId);
    if (!state?.pending || state.backups.size > 0) return;
    const entry = state.pending;
    if (entry.timer) {
      clearTimeout(entry.timer);
      entry.timer = null;
    }
    if (cloudAfter) entry.urgentCloud = true;
    this.writeEntry(noteId, state, entry);
  }

  async flushAll(cloudAfter = false): Promise<boolean> {
    for (let attempt = 0; attempt < 3; attempt++) {
      if (attempt > 0 && this.retryDelayMs > 0) {
        await new Promise((r) => setTimeout(r, this.retryDelayMs));
      }
      const waitFor: Promise<unknown>[] = [];
      // Synchronously dispatch all pending writes and backup completions first.
      for (const noteId of Array.from(this.notes.keys())) {
        this.flush(noteId, cloudAfter);
        const state = this.notes.get(noteId)!;
        for (const p of state.inFlightWrites) waitFor.push(p);
        for (const task of state.backups.values()) waitFor.push(task.promise);
      }
      await Promise.all(waitFor);
      if (!this.hasPendingOrBackups()) return true;
    }
    return !this.hasPendingOrBackups();
  }

  getPendingContent(noteId: string): string | null {
    return this.notes.get(noteId)?.pending?.content ?? null;
  }

  isBufferProtected(noteId: string): boolean {
    const state = this.notes.get(noteId);
    return Boolean(state && (state.pending !== null || state.backups.size > 0));
  }

  /**
   * Extracts the unsaved buffer into a tracked backup task. While the backup is in
   * flight, flush/blur/tab-switch cannot write it back to the original note, and
   * `isBufferProtected` remains true so remote UI events cannot overwrite editor text.
   */
  runConflictBackup(
    noteId: string,
    createCopy: (content: string) => Promise<unknown>
  ): Promise<BackupResult> {
    const state = this.getOrCreate(noteId);
    if (!state.pending) {
      return Promise.resolve({
        backedUp: false,
        hasNewerPending: false,
        restored: false,
      });
    }
    const entry = state.pending;
    if (entry.timer) {
      clearTimeout(entry.timer);
      entry.timer = null;
    }
    state.pending = null;

    const token = ++this.seq;
    const gen = state.generation;
    const task: BackupTask = {
      content: entry.content,
      promise: Promise.resolve({
        backedUp: false,
        hasNewerPending: false,
        restored: false,
      }),
      fallbackSent: false,
    };
    state.backups.set(token, task);
    this.syncDirty(noteId, state);

    task.promise = (async (): Promise<BackupResult> => {
      let succeeded = false;
      try {
        await createCopy(entry.content);
        succeeded = true;
      } catch {
        succeeded = false;
      }
      state.backups.delete(token);
      if (state.generation !== gen) {
        return {
          backedUp: false,
          hasNewerPending: state.pending !== null,
          restored: false,
        };
      }

      let restored = false;
      if (!succeeded && state.pending === null) {
        // Restore with a fresh higher seq so it writes over the pulled remote text.
        const restoredEntry: PendingEntry = {
          content: entry.content,
          timer: null,
          urgentCloud: true,
        };
        state.pending = restoredEntry;
        if (state.backups.size === 0) {
          this.armTimer(noteId, state, restoredEntry);
        }
        restored = true;
      } else if (
        state.backups.size === 0 &&
        state.pending !== null &&
        state.pending.timer === null
      ) {
        // Keystrokes arrived while backup was in flight; now safe to arm debounced write.
        this.armTimer(noteId, state, state.pending);
      }
      this.syncDirty(noteId, state);
      return {
        backedUp: succeeded,
        hasNewerPending: state.pending !== null,
        restored,
      };
    })();

    return task.promise;
  }

  discardNote(noteId: string): void {
    const state = this.notes.get(noteId);
    if (!state) return;
    if (state.pending?.timer) clearTimeout(state.pending.timer);
    state.pending = null;
    state.generation += 1;
    this.syncDirty(noteId, state);
  }

  resume(): void {
    this.disposed = false;
  }

  /**
   * Best-effort immediate persistence for unmount / unexpected WebView teardown:
   * synchronously dispatches pending buffers and safety-writes any in-flight backup
   * buffers back to their original note (duplicate copy is better than lost text).
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const [noteId, state] of this.notes) {
      for (const task of state.backups.values()) {
        if (!task.fallbackSent) {
          task.fallbackSent = true;
          this.dispatchWrite(
            noteId,
            state,
            task.content,
            ++this.seq,
            null,
            true
          );
        }
      }
      if (state.pending) {
        const entry = state.pending;
        if (entry.timer) clearTimeout(entry.timer);
        entry.timer = null;
        // Bypass the in-flight backup guard during teardown and dispatch with a
        // higher monotonic saveSeq so newer keystrokes are never dropped or overwritten
        // by an older backup safety write.
        this.dispatchWrite(
          noteId,
          state,
          entry.content,
          ++this.seq,
          entry,
          true
        );
      }
    }
  }

  private writeRawResult(
    noteId: string,
    state: NoteState,
    content: string,
    seq: number,
    entry: PendingEntry | null,
    urgentCloud: boolean
  ): Promise<void> {
    const gen = state.generation;
    let raw: Promise<unknown>;
    try {
      raw = this.options.writeContent(noteId, content, seq);
    } catch (err) {
      raw = Promise.reject(err);
    }
    const tracked: Promise<void> = Promise.resolve(raw)
      .then(
        () => {
          if (state.generation !== gen) return;
          if (entry !== null && state.pending === entry) state.pending = null;
          try {
            this.options.onSaveSuccess?.(noteId);
          } catch {
            // Ignore UI callback errors
          }
          if (urgentCloud) {
            try {
              this.options.flushCloudSync();
            } catch {
              // Best-effort trigger
            }
          }
          this.syncDirty(noteId, state);
        },
        (err) => {
          if (state.generation !== gen) return;
          this.syncDirty(noteId, state);
          if (entry === null || state.pending === entry) {
            try {
              this.options.onSaveError?.(noteId, err);
            } catch {
              // Ignore UI callback errors
            }
          }
        }
      )
      .then(() => {
        state.inFlightWrites.delete(tracked);
      });
    state.inFlightWrites.add(tracked);
    return tracked;
  }

  private dispatchWrite(
    noteId: string,
    state: NoteState,
    content: string,
    seq: number,
    entry: PendingEntry | null,
    urgentCloud: boolean
  ): void {
    void this.writeRawResult(noteId, state, content, seq, entry, urgentCloud);
  }

  private writeEntry(
    noteId: string,
    state: NoteState,
    entry: PendingEntry
  ): void {
    if (state.backups.size > 0) return;
    if (entry.timer) {
      clearTimeout(entry.timer);
      entry.timer = null;
    }
    void this.writeRawResult(
      noteId,
      state,
      entry.content,
      ++this.seq,
      entry,
      entry.urgentCloud
    );
  }

  private hasPendingOrBackups(): boolean {
    for (const state of this.notes.values()) {
      if (state.pending !== null || state.backups.size > 0) return true;
    }
    return false;
  }

  private getOrCreate(noteId: string): NoteState {
    let state = this.notes.get(noteId);
    if (!state) {
      state = {
        pending: null,
        inFlightWrites: new Set(),
        backups: new Map(),
        dirtyChain: Promise.resolve(),
        lastDirtyQueued: false,
        generation: 0,
      };
      this.notes.set(noteId, state);
    }
    return state;
  }

  private armTimer(
    noteId: string,
    state: NoteState,
    entry: PendingEntry
  ): void {
    if (entry.timer) clearTimeout(entry.timer);
    if (this.disposed) {
      this.writeEntry(noteId, state, entry);
      return;
    }
    entry.timer = setTimeout(() => {
      entry.timer = null;
      this.writeEntry(noteId, state, entry);
    }, this.debounceMs);
  }

  private syncDirty(noteId: string, state: NoteState): void {
    const desired =
      state.pending !== null || state.backups.size > 0;
    if (desired === state.lastDirtyQueued) return;
    state.lastDirtyQueued = desired;
    state.dirtyChain = state.dirtyChain
      .then(() =>
        Promise.resolve(this.options.setEditingDirty(noteId, desired))
      )
      .catch(() => {});
  }
}
