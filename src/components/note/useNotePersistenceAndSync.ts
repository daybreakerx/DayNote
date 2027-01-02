import {
  type Dispatch,
  type MutableRefObject,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { noteBridge, settingsBridge, syncBridge, trayBridge } from "../../lib/bridge";
import { t as tGlobal } from "../../lib/i18n";
import { NoteContentSaver } from "../../lib/noteContentSaver";
import { clearBlobUrlCache } from "../../lib/resolveImageSrc";
import {
  buildLocalConflictCopyTitle,
  shouldCreateRemotePullConflictCopy,
} from "../../lib/syncHelpers";
import type { DockHideMode, DockVisualState, Note, TabSummary } from "../../types/note";
import {
  clampNoteFontSize,
  DEFAULT_NOTE_FONT_SIZE,
  DEFAULT_SHORTCUTS,
  type NewNoteMode,
  type ShortcutConfig,
} from "../../types/settings";
import type { SyncSnapshot } from "../../types/sync";
import type { MarkdownEditorHandle } from "../ui/MarkdownEditor";
import { fireAndForget, getErrorMessage } from "./noteUtils";
import { useNoteEditorBindings } from "./useNoteEditorBindings";

interface UseNotePersistenceAndSyncParams {
  effectiveWindowLabel: string;
  initialNoteTitle: string;
  note: Note;
  setNote: Dispatch<SetStateAction<Note>>;
  setTabs: Dispatch<SetStateAction<TabSummary[]>>;
  currentNoteIdRef: MutableRefObject<string>;
  noteWidthRef: MutableRefObject<number>;
  collapsed: boolean;
  collapsedRef: MutableRefObject<boolean>;
  setCollapsed: Dispatch<SetStateAction<boolean>>;
  expandedHeightRef: MutableRefObject<number>;
  dockVisualState: DockVisualState;
  titleEditingRef: MutableRefObject<boolean>;
  setTitleDraft: Dispatch<SetStateAction<string>>;
  showTitleError: (message: string) => void;
  lastTypingAtRef: MutableRefObject<number>;
  notifyTypingActivity: () => void;
  editorRef: RefObject<MarkdownEditorHandle | null>;
  initialShortcuts?: ShortcutConfig;
  initialDockHideMode?: DockHideMode;
  initialDockStateHideMode?: DockHideMode;
  initialDockPeekWidth?: number;
  initialDockHandleLength?: number;
  initialNoteFontSize?: number;
  setDockHideMode: Dispatch<SetStateAction<DockHideMode>>;
  setDockPeekWidth: Dispatch<SetStateAction<number>>;
  setDockHandleLength: Dispatch<SetStateAction<number>>;
}

export function useNotePersistenceAndSync({
  effectiveWindowLabel,
  initialNoteTitle,
  note,
  setNote,
  setTabs,
  currentNoteIdRef,
  noteWidthRef,
  collapsed,
  collapsedRef,
  setCollapsed,
  expandedHeightRef,
  dockVisualState,
  titleEditingRef,
  setTitleDraft,
  showTitleError,
  lastTypingAtRef,
  notifyTypingActivity,
  editorRef,
  initialShortcuts,
  initialDockHideMode,
  initialDockStateHideMode,
  initialDockPeekWidth,
  initialDockHandleLength,
  initialNoteFontSize,
  setDockHideMode,
  setDockPeekWidth,
  setDockHandleLength,
}: UseNotePersistenceAndSyncParams) {
  const [shortcuts, setShortcuts] = useState<ShortcutConfig>(initialShortcuts ?? DEFAULT_SHORTCUTS);
  const [newNoteMode, setNewNoteMode] = useState<NewNoteMode>("window");
  const [welcomeCloudGuideDismissed, setWelcomeCloudGuideDismissed] = useState(true);
  const [noteFontSize, setNoteFontSize] = useState<number>(() =>
    typeof initialNoteFontSize === "number"
      ? clampNoteFontSize(initialNoteFontSize)
      : DEFAULT_NOTE_FONT_SIZE
  );
  const [syncSnapshot, setSyncSnapshot] = useState<SyncSnapshot | null>(null);
  const [unsavedErrorsByNote, setUnsavedErrorsByNote] = useState<Record<string, string>>({});
  const [noteTitles, setNoteTitles] = useState<string[]>([initialNoteTitle]);

  const mountedRef = useRef(true);
  const noticeRef = useRef<(message: string) => void>(() => {});
  const saveErrorStateRef = useRef<(noteId: string, message: string | null) => void>(() => {});
  const contentSaverRef = useRef<NoteContentSaver | null>(null);
  if (!contentSaverRef.current) {
    contentSaverRef.current = new NoteContentSaver({
      writeContent: (noteId, content, saveSeq) =>
        noteBridge.patchNote(noteId, { content }, saveSeq),
      setEditingDirty: (noteId, dirty) => syncBridge.setNoteEditingDirty(noteId, dirty),
      flushCloudSync: () => {
        void syncBridge.flushSyncNow().catch(() => {});
      },
      onSaveError: (noteId, error) => {
        const msg = tGlobal("note.localSaveFailed", {
          error: getErrorMessage(error),
        });
        saveErrorStateRef.current(noteId, msg);
        noticeRef.current(msg);
      },
      onSaveSuccess: (noteId) => {
        saveErrorStateRef.current(noteId, null);
      },
    });
  }
  const contentSaver = contentSaverRef.current;
  const urgentFlushAfterSaveRef = useRef(false);
  const deletingRef = useRef(false);

  noticeRef.current = (message: string) => {
    if (mountedRef.current) showTitleError(message);
  };

  saveErrorStateRef.current = (noteId: string, message: string | null) => {
    if (!mountedRef.current) return;
    setUnsavedErrorsByNote((prev) => {
      if (message === null) {
        if (!(noteId in prev)) return prev;
        const next = { ...prev };
        delete next[noteId];
        return next;
      }
      if (prev[noteId] === message) return prev;
      return { ...prev, [noteId]: message };
    });
  };

  const flushContentSave = useCallback(
    (flushCloudSync = false): Promise<boolean> => {
      if (deletingRef.current) return Promise.resolve(true);
      return contentSaver.flushAll(flushCloudSync);
    },
    [contentSaver]
  );

  const isBufferProtected = useCallback(
    (noteId: string) => contentSaver.isBufferProtected(noteId),
    [contentSaver]
  );

  const discardNoteBuffer = useCallback(
    (noteId: string) => {
      contentSaver.discardNote(noteId);
    },
    [contentSaver]
  );

  // Flush dirty edits when losing focus
  useEffect(() => {
    const onBlur = () => {
      void flushContentSave(true);
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [flushContentSave]);

  // Flush unsaved local buffer immediately when the tray Quit action requests pre-exit flush.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      syncBridge
        .subscribeFlushBeforeExit(() => {
          if (!active) return;
          void flushContentSave(true);
        })
        .then((fn) => {
          if (active) unsub = fn;
          else fn();
        })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, [flushContentSave]);

  const scheduleContentSave = useCallback(
    (nextContent: string) => {
      const targetNoteId = currentNoteIdRef.current;
      setNote((prev) => (prev.meta.id === targetNoteId ? { ...prev, content: nextContent } : prev));
      lastTypingAtRef.current = Date.now();
      notifyTypingActivity();

      const urgentCloud = urgentFlushAfterSaveRef.current;
      urgentFlushAfterSaveRef.current = false;
      contentSaver.schedule(targetNoteId, nextContent, { urgentCloud });
    },
    [contentSaver, currentNoteIdRef, lastTypingAtRef, notifyTypingActivity, setNote]
  );

  const refreshNoteTitles = useCallback(async () => {
    try {
      const nextTitles = await noteBridge.listNoteTitles();
      setNoteTitles((prev) =>
        prev.length === nextTitles.length && prev.every((title, idx) => title === nextTitles[idx])
          ? prev
          : nextTitles
      );
    } catch {
      // Keep the previous title list when a transient IPC refresh fails.
    }
  }, []);

  // Load all note titles for `[[` completion and wikilink existence styling.
  useEffect(() => {
    void refreshNoteTitles();
  }, [refreshNoteTitles]);

  // Keep note titles fresh when the tray menu refreshes (note created/renamed).
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        trayBridge.subscribeRefresh(() => {
          if (!active) return;
          void refreshNoteTitles();
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [refreshNoteTitles]);

  const editorBindings = useNoteEditorBindings({
    effectiveWindowLabel,
    noteId: note.meta.id,
    setNote,
    noteWidthRef,
    collapsed,
    collapsedRef,
    setCollapsed,
    expandedHeightRef,
    dockVisualState,
    noteFontSize,
    setNoteFontSize,
    urgentFlushAfterSaveRef,
    editorRef,
    refreshNoteTitles,
    showTitleError,
  });

  // Graceful close handshake from Rust: flush local writes & pending backups,
  // then acknowledge so Rust can destroy the WebView (timeout is backend-side).
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      noteBridge
        .subscribeWindowCloseFlush((token) => {
          if (!active) return;
          void noteBridge.ackWindowCloseFlush(token).catch(() => {});
          fireAndForget(
            (async () => {
              try {
                await contentSaver.flushAll(true);
              } finally {
                await noteBridge.confirmWindowClose(token).catch(() => {});
              }
            })()
          );
        })
        .then((fn) => {
          if (active) unsub = fn;
          else fn();
        })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, [contentSaver]);

  // Flush unsaved content on window unload / component unmount and release cached blob URLs.
  useEffect(() => {
    mountedRef.current = true;
    contentSaver.resume();
    const onBeforeUnload = () => {
      void flushContentSave(true);
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => {
      mountedRef.current = false;
      window.removeEventListener("beforeunload", onBeforeUnload);
      contentSaver.dispose();
      clearBlobUrlCache();
    };
  }, [contentSaver, flushContentSave]);

  // Keep title and content in sync with external edits (file explorer / Obsidian)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeNoteUpdated(note.meta.id, (payload) => {
          if (!mounted) return;
          const pendingContent = contentSaver.getPendingContent(payload.noteId);
          if (shouldCreateRemotePullConflictCopy(payload.source, payload.content, pendingContent)) {
            fireAndForget(
              (async () => {
                const result = await contentSaver.runConflictBackup(
                  payload.noteId,
                  async (bufferContent) => {
                    const existingTitles = await noteBridge.listNoteTitles().catch(() => []);
                    const title = buildLocalConflictCopyTitle(payload.title, existingTitles);
                    await noteBridge.createNote(
                      { title, content: bufferContent },
                      { openWindow: false }
                    );
                  }
                );
                if (!mounted) return;

                if (result.backedUp) {
                  showTitleError(tGlobal("note.remoteConflictSaved"));
                  if (currentNoteIdRef.current === payload.noteId) {
                    if (!titleEditingRef.current) {
                      setTitleDraft(payload.title);
                    }
                    setTabs((prev) =>
                      prev.some((t) => t.id === payload.noteId && t.title !== payload.title)
                        ? prev.map((t) =>
                            t.id === payload.noteId ? { ...t, title: payload.title } : t
                          )
                        : prev
                    );
                    if (!result.hasNewerPending) {
                      fireAndForget(
                        noteBridge
                          .getNote(payload.noteId)
                          .then((fresh) => {
                            if (!mounted || currentNoteIdRef.current !== fresh.meta.id) {
                              return;
                            }
                            setNote((prev) =>
                              prev.meta.id === fresh.meta.id &&
                              !contentSaver.isBufferProtected(fresh.meta.id)
                                ? fresh
                                : prev
                            );
                          })
                          .catch(() => {})
                      );
                    }
                  }
                } else {
                  if (result.restored && currentNoteIdRef.current === payload.noteId) {
                    const restoredContent = contentSaver.getPendingContent(payload.noteId);
                    if (restoredContent !== null) {
                      setNote((prev) =>
                        prev.meta.id === payload.noteId
                          ? { ...prev, content: restoredContent }
                          : prev
                      );
                    }
                  }
                  showTitleError(tGlobal("note.remoteConflictSaveFailed"));
                }
              })()
            );
            return;
          }

          if (currentNoteIdRef.current === payload.noteId && !titleEditingRef.current) {
            setTitleDraft(payload.title);
          }
          setTabs((prev) =>
            prev.some((t) => t.id === payload.noteId && t.title !== payload.title)
              ? prev.map((t) => (t.id === payload.noteId ? { ...t, title: payload.title } : t))
              : prev
          );
          const remoteContent = typeof payload.content === "string" ? payload.content : null;
          setNote((prev) => {
            const canSyncContent =
              remoteContent !== null &&
              prev.meta.id === payload.noteId &&
              !contentSaver.isBufferProtected(payload.noteId);
            const nextContent = canSyncContent ? remoteContent : prev.content;
            if (prev.meta.title === payload.title && prev.content === nextContent) {
              return prev;
            }
            return {
              ...prev,
              meta: { ...prev.meta, title: payload.title },
              content: nextContent,
            };
          });
        })
      ).then((fn) => {
        if (typeof fn !== "function") return;
        if (mounted) {
          unsub = fn;
        } else {
          fn();
        }
      })
    );

    return () => {
      mounted = false;
      unsub?.();
    };
  }, [
    contentSaver,
    currentNoteIdRef,
    note.meta.id,
    setNote,
    setTabs,
    setTitleDraft,
    showTitleError,
    titleEditingRef,
  ]);

  const { isNoteFontSavePending } = editorBindings;

  // Sync global shortcuts, dock dimensions, font size, and newNoteMode from settings snapshot and live changes
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let updatedByEvent = false;
    let lastNotesDir: string | undefined;

    fireAndForget(
      Promise.resolve(
        settingsBridge.subscribeSettingsChanged((snapshot) => {
          if (!active || !snapshot) return;
          updatedByEvent = true;
          setShortcuts(snapshot.shortcuts);
          setNewNoteMode(snapshot.newNoteMode);
          if (typeof snapshot.welcomeCloudGuideDismissed === "boolean") {
            setWelcomeCloudGuideDismissed(snapshot.welcomeCloudGuideDismissed);
          }
          if (snapshot.dockHideMode) {
            setDockHideMode(snapshot.dockHideMode);
          }
          if (typeof snapshot.dockPeekWidth === "number") {
            setDockPeekWidth(snapshot.dockPeekWidth);
          }
          if (typeof snapshot.dockHandleLength === "number") {
            setDockHandleLength(snapshot.dockHandleLength);
          }
          if (typeof snapshot.noteFontSize === "number" && !isNoteFontSavePending()) {
            setNoteFontSize(clampNoteFontSize(snapshot.noteFontSize));
          }
          if (lastNotesDir !== undefined && snapshot.notesDir !== lastNotesDir) {
            noteBridge.clearImageCache();
            void refreshNoteTitles();
          }
          lastNotesDir = snapshot.notesDir;
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    fireAndForget(
      Promise.resolve(settingsBridge.getSettings()).then((snapshot) => {
        if (active && snapshot && !updatedByEvent) {
          setNewNoteMode(snapshot.newNoteMode);
          if (typeof snapshot.welcomeCloudGuideDismissed === "boolean") {
            setWelcomeCloudGuideDismissed(snapshot.welcomeCloudGuideDismissed);
          }
          if (!initialShortcuts) {
            setShortcuts(snapshot.shortcuts);
          }
          if (
            initialDockHideMode === undefined &&
            !initialDockStateHideMode &&
            snapshot.dockHideMode
          ) {
            setDockHideMode(snapshot.dockHideMode);
          }
          if (initialDockPeekWidth === undefined && typeof snapshot.dockPeekWidth === "number") {
            setDockPeekWidth(snapshot.dockPeekWidth);
          }
          if (
            initialDockHandleLength === undefined &&
            typeof snapshot.dockHandleLength === "number"
          ) {
            setDockHandleLength(snapshot.dockHandleLength);
          }
          if (
            initialNoteFontSize === undefined &&
            typeof snapshot.noteFontSize === "number" &&
            !isNoteFontSavePending()
          ) {
            setNoteFontSize(clampNoteFontSize(snapshot.noteFontSize));
          }
          lastNotesDir = snapshot.notesDir;
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [
    initialDockHandleLength,
    initialDockHideMode,
    initialDockPeekWidth,
    initialDockStateHideMode,
    initialNoteFontSize,
    initialShortcuts,
    isNoteFontSavePending,
    refreshNoteTitles,
    setDockHandleLength,
    setDockHideMode,
    setDockPeekWidth,
  ]);

  // Subscribe to cloud sync snapshot so header dot reacts immediately to auth/sync alerts
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      syncBridge.getSnapshot().then((snap) => {
        if (active) setSyncSnapshot(snap);
      })
    );
    fireAndForget(
      syncBridge
        .subscribeSyncChanged((snap) => {
          if (active) setSyncSnapshot(snap);
        })
        .then((fn) => {
          if (active) unsub = fn;
          else fn();
        })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, []);

  return {
    shortcuts,
    newNoteMode,
    welcomeCloudGuideDismissed,
    setWelcomeCloudGuideDismissed,
    noteFontSize,
    noteFontBadge: editorBindings.noteFontBadge,
    syncSnapshot,
    setSyncSnapshot,
    unsavedErrorsByNote,
    noteTitles,
    deletingRef,
    flushContentSave,
    scheduleContentSave,
    isBufferProtected,
    discardNoteBuffer,
    refreshNoteTitles,
    handleOpenLink: editorBindings.handleOpenLink,
    handleOpenWikilink: editorBindings.handleOpenWikilink,
    handlePasteImage: editorBindings.handlePasteImage,
    handleResolveImageSrc: editorBindings.handleResolveImageSrc,
    handleFoldedHeadingsChange: editorBindings.handleFoldedHeadingsChange,
  };
}
