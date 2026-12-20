import {
  BookOpen,
  ChevronDown,
  ChevronUp,
  Lock,
  LockOpen,
  MoreHorizontal,
  PanelLeftClose,
  PanelRightClose,
  PanelTopClose,
  Pencil,
  Pin,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import {
  cheatsheetBridge,
  isTauriRuntime,
  noteBridge,
  settingsBridge,
  trayBridge,
} from "../lib/bridge";
import {
  NOTE_COLORS,
  NOTE_THEMES,
  type DockEdge,
  type DockStatePayload,
  type DockVisualState,
  type Note,
  type NoteColor,
} from "../types/note";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type ShortcutConfig,
} from "../types/settings";
import { MarkdownEditor, type MarkdownEditorHandle } from "./MarkdownEditor";
import { Tooltip } from "./Tooltip";

interface DockHandleMetrics {
  offset?: number;
  length: number;
  thickness: number;
}

interface StickyNoteWindowProps {
  initialNote: Note;
  initialDockState?: DockStatePayload;
  autoFocusTitle?: boolean;
  initialShortcuts?: ShortcutConfig;
  initialDockPeekWidth?: number;
  initialDockHandleLength?: number;
}

const DOCK_EDGE_LABEL: Record<DockEdge, string> = {
  left: "左侧",
  right: "右侧",
  top: "顶部",
};

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

export function StickyNoteWindow({
  initialNote,
  initialDockState,
  autoFocusTitle = false,
  initialShortcuts,
  initialDockPeekWidth,
  initialDockHandleLength,
}: StickyNoteWindowProps) {
  const initialDockEdge: DockEdge | null =
    initialDockState !== undefined
      ? initialDockState.dockEdge
      : initialNote.meta.dockEdge ?? null;

  const [note, setNote] = useState<Note>(initialNote);
  const [dockEdge, setDockEdge] = useState<DockEdge | null>(initialDockEdge);
  const [dockVisualState, setDockVisualState] = useState<DockVisualState>(
    initialDockState?.visualState ??
      (initialDockEdge ? "expanded" : "normal")
  );
  const [autoHidePaused, setAutoHidePaused] = useState(
    initialDockState?.autoHidePaused ?? false
  );
  const [shortcuts, setShortcuts] = useState<ShortcutConfig>(
    initialShortcuts ?? DEFAULT_SHORTCUTS
  );
  const [dockPeekWidth, setDockPeekWidth] = useState<number>(
    initialDockPeekWidth ?? DEFAULT_DOCK_PEEK_WIDTH
  );
  const [dockHandleLength, setDockHandleLength] = useState<number>(
    initialDockHandleLength ?? DEFAULT_DOCK_HANDLE_LENGTH
  );
  const [dockHandleMetrics, setDockHandleMetrics] =
    useState<DockHandleMetrics | null>(() => {
      if (initialDockState?.visualState !== "hidden") return null;
      return {
        offset: initialDockState.handleOffset,
        length:
          initialDockState.handleLength ??
          initialDockHandleLength ??
          DEFAULT_DOCK_HANDLE_LENGTH,
        thickness:
          initialDockState.handleThickness ??
          initialDockPeekWidth ??
          DEFAULT_DOCK_PEEK_WIDTH,
      };
    });
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [editingTitle, setEditingTitle] = useState(Boolean(autoFocusTitle));
  const [titleDraft, setTitleDraft] = useState(initialNote.meta.title);
  const [titleError, setTitleError] = useState<string | null>(null);
  const [noteTitles, setNoteTitles] = useState<string[]>([
    initialNote.meta.title,
  ]);

  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const confirmTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const titleErrorTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const pendingContentRef = useRef<string | null>(null);
  const deletingRef = useRef(false);
  const lastActivitySentRef = useRef(0);
  const menuPopoverRef = useRef<HTMLDivElement | null>(null);
  const moreButtonRef = useRef<HTMLButtonElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const titleEditingRef = useRef(Boolean(autoFocusTitle));
  const titleDragCleanupRef = useRef<(() => void) | null>(null);
  const expandedHeightRef = useRef<number>(Math.max(initialNote.meta.height, 260));
  const hasInitialDockStateRef = useRef(Boolean(initialDockState));
  const editorRef = useRef<MarkdownEditorHandle | null>(null);
  const collapsedRef = useRef(note.meta.collapsed);
  collapsedRef.current = note.meta.collapsed;
  const noteWidthRef = useRef(note.meta.width);
  noteWidthRef.current = note.meta.width;
  const dockPeekWidthRef = useRef(dockPeekWidth);
  dockPeekWidthRef.current = dockPeekWidth;
  const dockHandleLengthRef = useRef(dockHandleLength);
  dockHandleLengthRef.current = dockHandleLength;

  const theme = NOTE_THEMES[note.meta.color] ?? NOTE_THEMES.yellow;
  const btnHoverClass = theme.isDark ? "hover:bg-white/15" : "hover:bg-black/10";
  const activeBtnBg = theme.isDark
    ? "rgba(255, 255, 255, 0.18)"
    : "rgba(0, 0, 0, 0.13)";

  const flushContentSave = useCallback(() => {
    if (deletingRef.current) return;
    if (saveTimerRef.current) {
      clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    const pending = pendingContentRef.current;
    if (pending !== null) {
      pendingContentRef.current = null;
      fireAndForget(noteBridge.patchNote(note.meta.id, { content: pending }));
    }
  }, [note.meta.id]);

  const scheduleContentSave = useCallback(
    (nextContent: string) => {
      setNote((prev) => ({ ...prev, content: nextContent }));
      pendingContentRef.current = nextContent;

      // Throttle typing heartbeat to DockManager so active typing never auto-hides the window
      const now = Date.now();
      if (now - lastActivitySentRef.current > 500) {
        lastActivitySentRef.current = now;
        void noteBridge.notifyNoteActivity(note.meta.id, true);
      }

      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      saveTimerRef.current = setTimeout(() => {
        saveTimerRef.current = null;
        if (deletingRef.current) return;
        const payload = pendingContentRef.current;
        pendingContentRef.current = null;
        if (payload !== null) {
          fireAndForget(noteBridge.patchNote(note.meta.id, { content: payload }));
        }
      }, 300);
    },
    [note.meta.id]
  );

  const resetDeleteConfirm = useCallback(() => {
    setConfirmDelete(false);
    if (confirmTimerRef.current) {
      clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = null;
    }
  }, []);

  const showTitleError = useCallback((message: string) => {
    setTitleError(message);
    if (titleErrorTimerRef.current) {
      clearTimeout(titleErrorTimerRef.current);
    }
    titleErrorTimerRef.current = setTimeout(() => {
      titleErrorTimerRef.current = null;
      setTitleError(null);
    }, 2500);
  }, []);

  const refreshNoteTitles = useCallback(async () => {
    try {
      const notes = await noteBridge.listNotes();
      setNoteTitles(
        notes
          .map((item) => item.meta.title)
          .filter((title): title is string => Boolean(title))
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

  // Listen for Markdown insertions from the CheatSheet window.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let rafId: number | null = null;

    fireAndForget(
      Promise.resolve(
        cheatsheetBridge.subscribeInsertMarkdown((payload) => {
          if (!active) return;
          if (collapsedRef.current) {
            setNote((prev) => ({
              ...prev,
              meta: { ...prev.meta, collapsed: false },
            }));
            fireAndForget(
              noteBridge.patchNote(note.meta.id, { collapsed: false })
            );
            fireAndForget(
              noteBridge.setWindowHeight(
                noteWidthRef.current,
                expandedHeightRef.current
              )
            );
            if (rafId !== null) window.cancelAnimationFrame(rafId);
            rafId = window.requestAnimationFrame(() => {
              rafId = null;
              if (!active) return;
              editorRef.current?.insertMarkdown(payload);
            });
            return;
          }
          editorRef.current?.insertMarkdown(payload);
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
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      unsub?.();
    };
  }, [note.meta.id]);

  // Intercept Ctrl+/ (Windows/Linux) or Cmd+/ (macOS) in capture phase before CodeMirror handles it.
  useEffect(() => {
    const isMac =
      typeof navigator !== "undefined" &&
      /Mac|iPhone|iPad/i.test(navigator.platform);
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      const primaryMod = isMac
        ? e.metaKey && !e.ctrlKey
        : e.ctrlKey && !e.metaKey;
      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        !e.isComposing &&
        (e.key === "/" || e.code === "Slash")
      ) {
        e.preventDefault();
        e.stopPropagation();
        fireAndForget(cheatsheetBridge.openWindow());
      }
    };
    window.addEventListener("keydown", onCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onCaptureKeyDown, true);
    };
  }, []);

  // Flush unsaved content on window unload / component unmount
  useEffect(() => {
    const onBeforeUnload = () => {
      flushContentSave();
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      flushContentSave();
      if (confirmTimerRef.current) {
        clearTimeout(confirmTimerRef.current);
        confirmTimerRef.current = null;
      }
      if (titleErrorTimerRef.current) {
        clearTimeout(titleErrorTimerRef.current);
        titleErrorTimerRef.current = null;
      }
      titleDragCleanupRef.current?.();
      titleDragCleanupRef.current = null;
    };
  }, [flushContentSave]);

  // Sync dock state from Rust DockManager (single source of truth)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    const applyDockState = (state: DockStatePayload) => {
      if (!mounted || !state) return;
      setDockEdge(state.dockEdge);
      setDockVisualState(state.visualState);
      setAutoHidePaused(state.autoHidePaused);
      if (state.visualState === "hidden") {
        setDockHandleMetrics((prev) => ({
          offset: state.handleOffset ?? prev?.offset,
          length:
            state.handleLength ?? prev?.length ?? dockHandleLengthRef.current,
          thickness:
            state.handleThickness ??
            prev?.thickness ??
            dockPeekWidthRef.current,
        }));
      } else {
        setDockHandleMetrics(null);
      }
      setNote((prev) =>
        prev.meta.dockEdge === state.dockEdge
          ? prev
          : { ...prev, meta: { ...prev.meta, dockEdge: state.dockEdge } }
      );
    };

    if (!hasInitialDockStateRef.current) {
      fireAndForget(
        Promise.resolve(noteBridge.getDockState(note.meta.id)).then(
          applyDockState
        )
      );
    } else {
      hasInitialDockStateRef.current = false;
    }

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeDockState(note.meta.id, applyDockState)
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
  }, [note.meta.id]);

  // Keep title and content in sync with external edits (file explorer / Obsidian)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeNoteUpdated(note.meta.id, (payload) => {
          if (!mounted) return;
          setNote((prev) => {
            const canSyncContent =
              payload.content !== undefined &&
              pendingContentRef.current === null &&
              saveTimerRef.current === null;
            const nextContent = canSyncContent
              ? payload.content!
              : prev.content;
            if (
              prev.meta.title === payload.title &&
              prev.content === nextContent
            ) {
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
  }, [note.meta.id]);

  // Sync global shortcuts from settings snapshot and live settings changes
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
          if (typeof snapshot.dockPeekWidth === "number") {
            setDockPeekWidth(snapshot.dockPeekWidth);
          }
          if (typeof snapshot.dockHandleLength === "number") {
            setDockHandleLength(snapshot.dockHandleLength);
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

    if (
      !initialShortcuts ||
      initialDockPeekWidth === undefined ||
      initialDockHandleLength === undefined
    ) {
      fireAndForget(
        Promise.resolve(settingsBridge.getSettings()).then((snapshot) => {
          if (active && snapshot && !updatedByEvent) {
            setShortcuts(snapshot.shortcuts);
            if (typeof snapshot.dockPeekWidth === "number") {
              setDockPeekWidth(snapshot.dockPeekWidth);
            }
            if (typeof snapshot.dockHandleLength === "number") {
              setDockHandleLength(snapshot.dockHandleLength);
            }
          }
        })
      );
    }

    return () => {
      active = false;
      unsub?.();
    };
  }, [
    initialDockHandleLength,
    initialDockPeekWidth,
    initialShortcuts,
    refreshNoteTitles,
  ]);

  // Hold docked window open while popover menu or title editing is active
  useEffect(() => {
    fireAndForget(
      noteBridge.notifyNoteActivity(
        note.meta.id,
        false,
        menuOpen || editingTitle
      )
    );
  }, [editingTitle, menuOpen, note.meta.id]);

  // Focus and select the title input whenever title editing starts (also handles autoFocusTitle on mount)
  useEffect(() => {
    if (!editingTitle) return;
    const input = titleInputRef.current;
    if (!input) return;

    input.focus();
    input.select();
    const raf = window.requestAnimationFrame(() => {
      input.focus();
      input.select();
    });
    const timer = setTimeout(() => {
      if (document.activeElement !== input) {
        input.focus();
        input.select();
      }
    }, 50);

    return () => {
      window.cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [editingTitle]);

  const beginTitleEdit = useCallback(() => {
    titleEditingRef.current = true;
    setTitleDraft(note.meta.title);
    setEditingTitle(true);
  }, [note.meta.title]);

  const handleTitleMouseDown = useCallback(
    (event: ReactMouseEvent<HTMLButtonElement>) => {
      event.stopPropagation();
      if (event.button !== 0 || event.detail > 1) return;

      titleDragCleanupRef.current?.();

      const startX = event.clientX;
      const startY = event.clientY;
      const cleanup = () => {
        window.removeEventListener("mousemove", onMouseMove);
        window.removeEventListener("mouseup", onMouseUp);
        window.removeEventListener("blur", onMouseUp);
        if (titleDragCleanupRef.current === cleanup) {
          titleDragCleanupRef.current = null;
        }
      };

      const onMouseMove = (moveEvent: MouseEvent) => {
        if ((moveEvent.buttons & 1) === 0) {
          cleanup();
          return;
        }
        const dist = Math.hypot(
          moveEvent.clientX - startX,
          moveEvent.clientY - startY
        );
        if (dist >= 4) {
          cleanup();
          fireAndForget(noteBridge.startWindowDragging());
        }
      };

      const onMouseUp = () => {
        cleanup();
      };

      titleDragCleanupRef.current = cleanup;
      window.addEventListener("mousemove", onMouseMove);
      window.addEventListener("mouseup", onMouseUp);
      window.addEventListener("blur", onMouseUp);
    },
    []
  );

  // Close popover on outside click; handle F2 (rename) and Esc (close menu / quick-hide docked note)
  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      if (!menuOpen) return;
      const target = e.target as Node | null;
      if (
        target &&
        menuPopoverRef.current &&
        !menuPopoverRef.current.contains(target) &&
        !moreButtonRef.current?.contains(target)
      ) {
        setMenuOpen(false);
        resetDeleteConfirm();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.key === "F2" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.isComposing
      ) {
        if (!editingTitle) {
          e.preventDefault();
          setMenuOpen(false);
          resetDeleteConfirm();
          beginTitleEdit();
        }
        return;
      }
      if (e.key !== "Escape") return;
      if (menuOpen) {
        setMenuOpen(false);
        resetDeleteConfirm();
        return;
      }
      if (editingTitle) return;
      if (dockEdge && dockVisualState === "expanded") {
        fireAndForget(noteBridge.hideDockedNote(note.meta.id));
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [
    beginTitleEdit,
    dockEdge,
    dockVisualState,
    editingTitle,
    menuOpen,
    note.meta.id,
    resetDeleteConfirm,
  ]);

  const cancelTitleEdit = useCallback(() => {
    titleEditingRef.current = false;
    setTitleDraft(note.meta.title);
    setEditingTitle(false);
  }, [note.meta.title]);

  const commitTitleEdit = useCallback(async () => {
    if (!titleEditingRef.current) return;
    titleEditingRef.current = false;
    setEditingTitle(false);

    const originalTitle = note.meta.title;
    if (titleDraft.trim() === originalTitle) {
      setTitleDraft(originalTitle);
      return;
    }

    try {
      const updated = await noteBridge.renameNote(note.meta.id, titleDraft);
      setTitleDraft(updated.meta.title);
      setTitleError(null);
      setNote((prev) => ({
        ...prev,
        meta: { ...prev.meta, title: updated.meta.title },
      }));
      await refreshNoteTitles();
    } catch (error) {
      setTitleDraft(originalTitle);
      showTitleError(getErrorMessage(error));
    }
  }, [
    note.meta.id,
    note.meta.title,
    refreshNoteTitles,
    showTitleError,
    titleDraft,
  ]);

  const handleTitleKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      void commitTitleEdit();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancelTitleEdit();
    }
  };

  const handleNewNote = async () => {
    await noteBridge.createNote({
      color: note.meta.color,
      anchorNoteId: note.meta.id,
    });
    await refreshNoteTitles();
  };

  const handleTogglePin = async () => {
    const pinned = !note.meta.pinned;
    const updated = await noteBridge.patchNote(note.meta.id, { pinned });
    setNote((prev) => ({ ...prev, meta: updated.meta }));
  };

  const handleToggleDock = async () => {
    const updated = await noteBridge.toggleNoteDock(note.meta.id);
    setNote((prev) => ({ ...prev, meta: updated.meta }));
    const nextEdge = updated.meta.dockEdge ?? null;
    setDockEdge(nextEdge);
    setDockVisualState(nextEdge ? "expanded" : "normal");
    if (!nextEdge) {
      setAutoHidePaused(false);
    }
  };

  const handleToggleAutoHidePause = async () => {
    const next = await noteBridge.toggleDockAutoHidePause(note.meta.id);
    setAutoHidePaused(next.autoHidePaused);
    setDockEdge(next.dockEdge);
    setDockVisualState(next.visualState);
    setNote((prev) =>
      prev.meta.dockEdge === next.dockEdge
        ? prev
        : { ...prev, meta: { ...prev.meta, dockEdge: next.dockEdge } }
    );
  };

  const handleToggleCollapse = async () => {
    setMenuOpen(false);
    resetDeleteConfirm();
    const collapsed = !note.meta.collapsed;
    if (collapsed && typeof window !== "undefined" && window.innerHeight > 60) {
      expandedHeightRef.current = Math.max(window.innerHeight, 220);
    }
    const updated = await noteBridge.patchNote(note.meta.id, { collapsed });
    setNote((prev) => ({ ...prev, meta: updated.meta }));
    await noteBridge.setWindowHeight(
      updated.meta.width,
      collapsed ? 44 : expandedHeightRef.current
    );
  };

  const handleColorChange = async (color: NoteColor) => {
    setMenuOpen(false);
    resetDeleteConfirm();
    const updated = await noteBridge.patchNote(note.meta.id, { color });
    setNote((prev) => ({ ...prev, meta: updated.meta }));
  };

  const handleDelete = async () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      if (confirmTimerRef.current) clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = setTimeout(() => {
        confirmTimerRef.current = null;
        setConfirmDelete(false);
      }, 2500);
      return;
    }
    deletingRef.current = true;
    if (saveTimerRef.current) {
      clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    pendingContentRef.current = null;
    resetDeleteConfirm();
    setMenuOpen(false);
    try {
      await noteBridge.deleteNote(note.meta.id);
      void refreshNoteTitles();
    } catch (error) {
      deletingRef.current = false;
      showTitleError(getErrorMessage(error));
    }
  };

  const handleOpenLink = useCallback((url: string) => {
    void noteBridge.openExternalUrl(url);
  }, []);

  const handleOpenWikilink = useCallback(
    async (target: string) => {
      try {
        await noteBridge.openOrCreateWikilink(target, note.meta.id);
        await refreshNoteTitles();
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [note.meta.id, refreshNoteTitles, showTitleError]
  );

  const handlePasteImage = useCallback(
    async (mimeType: string, bytes: Uint8Array): Promise<string | null> => {
      try {
        const result = await noteBridge.savePastedImage(mimeType, bytes);
        return result.relPath;
      } catch (error) {
        showTitleError(`粘贴图片失败：${getErrorMessage(error)}`);
        return null;
      }
    },
    [showTitleError]
  );

  const handleResolveImageSrc = useCallback(
    async (src: string): Promise<string | null> => {
      try {
        return await noteBridge.readNoteImage(src);
      } catch {
        return null;
      }
    },
    []
  );

  const handleFoldedHeadingsChange = useCallback(
    (foldedHeadings: string[]) => {
      setNote((prev) => ({
        ...prev,
        meta: { ...prev.meta, foldedHeadings },
      }));
      fireAndForget(noteBridge.patchNote(note.meta.id, { foldedHeadings }));
    },
    [note.meta.id]
  );

  const isDockedHidden = dockVisualState === "hidden" && dockEdge !== null;
  const isWindowsNativeClip =
    isTauriRuntime() &&
    typeof navigator !== "undefined" &&
    /Win/i.test(navigator.userAgent);
  const tagThickness = dockHandleMetrics?.thickness ?? dockPeekWidth;
  const tagLength = dockHandleMetrics?.length ?? dockHandleLength;
  const tagOffset = dockHandleMetrics?.offset;
  const tagRadius = Math.min(6, Math.max(2, tagThickness));

  const themeVars = {
    backgroundColor: isDockedHidden && isWindowsNativeClip ? theme.edgeColor : theme.bg,
    color: theme.text,
    border: isDockedHidden ? "none" : `1px solid ${theme.border}`,
    "--dn-code-bg": theme.isDark
      ? "rgba(255, 255, 255, 0.12)"
      : "rgba(0, 0, 0, 0.08)",
    "--dn-quote-border": theme.isDark
      ? "rgba(255, 255, 255, 0.28)"
      : "rgba(0, 0, 0, 0.22)",
    "--dn-scrollbar": theme.isDark
      ? "rgba(255, 255, 255, 0.22)"
      : "rgba(0, 0, 0, 0.16)",
    "--dn-accent": theme.accent,
    "--dn-highlight-bg": theme.isDark
      ? "rgba(250, 204, 21, 0.28)"
      : "rgba(250, 204, 21, 0.44)",
  } as CSSProperties;

  const DockIcon =
    dockEdge === "left"
      ? PanelLeftClose
      : dockEdge === "top"
        ? PanelTopClose
        : PanelRightClose;

  const dockTooltip = dockEdge
    ? `取消${DOCK_EDGE_LABEL[dockEdge]}贴边`
    : "贴边隐藏（可拖至边缘吸附）";

  const pauseTooltip = autoHidePaused
    ? "恢复贴边自动隐藏"
    : "暂时不贴边隐藏（保持当前位置）";

  return (
    <div
      className="group/win relative flex h-screen w-screen flex-col overflow-hidden select-none"
      style={themeVars}
    >
      <style>{`@keyframes daynote-title-error-in {
        0% { opacity: 0; transform: translateY(-4px); }
        100% { opacity: 1; transform: translateY(0); }
      }`}</style>
      {/* Frameless drag header (double-click blank area to collapse/expand) */}
      <header
        data-tauri-drag-region
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest("button, input")) return;
          void handleToggleCollapse();
        }}
        className="flex h-10 shrink-0 items-center justify-between px-2"
        style={{
          backgroundColor: theme.headerBg,
          borderBottom: note.meta.collapsed ? "none" : `1px solid ${theme.border}`,
        }}
      >
        <div
          data-tauri-drag-region
          className="flex min-w-0 flex-1 items-center gap-1 pr-2"
        >
          <Tooltip
            content="新建便签"
            shortcut={formatShortcutLabel(shortcuts.newNote)}
            align="start"
          >
            <button
              type="button"
              aria-label="新建便签"
              onClick={() => void handleNewNote()}
              className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition ${btnHoverClass}`}
            >
              <Plus className="h-4 w-4" />
            </button>
          </Tooltip>

          {editingTitle ? (
            <input
              ref={titleInputRef}
              type="text"
              value={titleDraft}
              onChange={(e) => setTitleDraft(e.target.value)}
              onBlur={() => void commitTitleEdit()}
              onKeyDown={handleTitleKeyDown}
              onMouseDown={(e) => e.stopPropagation()}
              onDoubleClick={(e) => e.stopPropagation()}
              aria-label="便签标题"
              className="h-6 min-w-0 max-w-[180px] flex-1 rounded-md border px-1.5 text-xs font-medium outline-none"
              style={{
                backgroundColor: theme.isDark
                  ? "rgba(255, 255, 255, 0.12)"
                  : "rgba(255, 255, 255, 0.62)",
                borderColor: theme.accent,
                color: theme.text,
              }}
            />
          ) : (
            <div
              data-tauri-drag-region
              className="flex min-w-0 flex-1 items-center [&>span]:min-w-0 [&>span]:max-w-full [&>span]:shrink"
            >
              <Tooltip
                content="双击重命名"
                shortcut="F2"
                align="start"
                disabled={editingTitle}
              >
                <button
                  type="button"
                  aria-label="双击重命名"
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    beginTitleEdit();
                  }}
                  onMouseDown={handleTitleMouseDown}
                  className={`inline-flex max-w-full min-w-0 cursor-default items-center rounded-md px-1.5 py-0.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/12" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="block truncate text-xs font-medium">
                    {note.meta.title}
                  </span>
                </button>
              </Tooltip>
            </div>
          )}
        </div>

        <div className="relative flex shrink-0 items-center gap-0.5">
          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              dockEdge !== null || menuOpen
                ? "w-7 opacity-100"
                : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100"
            }`}
          >
            <Tooltip content={dockTooltip}>
              <button
                type="button"
                aria-label={dockTooltip}
                onClick={() => void handleToggleDock()}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  backgroundColor: dockEdge ? activeBtnBg : undefined,
                  opacity: dockEdge ? 1 : undefined,
                }}
              >
                <DockIcon className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
          </div>

          {dockEdge !== null && (
            <Tooltip content={pauseTooltip}>
              <button
                type="button"
                aria-label={pauseTooltip}
                onClick={() => void handleToggleAutoHidePause()}
                className={`flex h-7 w-7 items-center justify-center rounded-md opacity-80 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  backgroundColor: autoHidePaused ? activeBtnBg : undefined,
                  color: autoHidePaused ? theme.accent : undefined,
                  opacity: autoHidePaused ? 1 : undefined,
                }}
              >
                {autoHidePaused ? (
                  <Lock className="h-3.5 w-3.5" />
                ) : (
                  <LockOpen className="h-3.5 w-3.5" />
                )}
              </button>
            </Tooltip>
          )}

          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              note.meta.pinned || menuOpen
                ? "w-7 opacity-100"
                : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100"
            }`}
          >
            <Tooltip content={note.meta.pinned ? "取消置顶" : "窗口置顶"}>
              <button
                type="button"
                aria-label={note.meta.pinned ? "取消置顶" : "窗口置顶"}
                onClick={() => void handleTogglePin()}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  backgroundColor: note.meta.pinned ? activeBtnBg : undefined,
                  opacity: note.meta.pinned ? 1 : undefined,
                }}
              >
                <Pin
                  className="h-3.5 w-3.5"
                  style={{
                    transform: note.meta.pinned ? "rotate(0deg)" : "rotate(45deg)",
                  }}
                />
              </button>
            </Tooltip>
          </div>

          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              note.meta.collapsed || menuOpen
                ? "w-7 opacity-100"
                : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100"
            }`}
          >
            <Tooltip content={note.meta.collapsed ? "展开便签" : "折叠便签"}>
              <button
                type="button"
                aria-label={note.meta.collapsed ? "展开便签" : "折叠便签"}
                onClick={() => void handleToggleCollapse()}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              >
                {note.meta.collapsed ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronUp className="h-4 w-4" />
                )}
              </button>
            </Tooltip>
          </div>

          <Tooltip content="更多选项" disabled={menuOpen}>
            <button
              ref={moreButtonRef}
              type="button"
              aria-label="更多选项"
              onClick={() => {
                if (menuOpen) {
                  setMenuOpen(false);
                  resetDeleteConfirm();
                } else {
                  setMenuOpen(true);
                }
              }}
              className={`flex h-7 w-7 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              style={{
                backgroundColor: menuOpen ? activeBtnBg : undefined,
                opacity: menuOpen ? 1 : undefined,
              }}
            >
              <MoreHorizontal className="h-3.5 w-3.5" />
            </button>
          </Tooltip>

          <Tooltip content="隐藏便签" align="end">
            <button
              type="button"
              aria-label="隐藏便签"
              onClick={() => {
                flushContentSave();
                fireAndForget(noteBridge.hideNote(note.meta.id));
              }}
              className={`flex h-7 w-7 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>

          {menuOpen &&
            (note.meta.collapsed ? (
              <div
                ref={menuPopoverRef}
                onDoubleClick={(e) => e.stopPropagation()}
                onMouseDown={(e) => e.stopPropagation()}
                className="dn-popover-in fixed right-[98px] top-1/2 z-30 flex max-w-[calc(100vw-106px)] -translate-y-1/2 items-center gap-1 rounded-lg px-1.5 py-1 shadow-xl"
                style={{
                  backgroundColor: theme.bg,
                  border: `1px solid ${theme.border}`,
                  color: theme.text,
                }}
              >
                {NOTE_COLORS.map((color) => (
                  <Tooltip
                    key={color}
                    content={NOTE_THEMES[color].label}
                    side="left"
                  >
                    <button
                      type="button"
                      aria-label={NOTE_THEMES[color].label}
                      onClick={() => void handleColorChange(color)}
                      className="h-3.5 w-3.5 rounded-full transition hover:scale-110"
                      style={{
                        backgroundColor: NOTE_THEMES[color].swatch,
                        outline:
                          color === note.meta.color
                            ? `2px solid ${theme.text}`
                            : "none",
                        outlineOffset: "1px",
                      }}
                    />
                  </Tooltip>
                ))}
                <div
                  className="mx-0.5 h-4 w-px shrink-0"
                  style={{ backgroundColor: theme.border }}
                />
                <Tooltip content="重命名" shortcut="F2" side="left">
                  <button
                    type="button"
                    aria-label="重命名"
                    onClick={() => {
                      setMenuOpen(false);
                      resetDeleteConfirm();
                      beginTitleEdit();
                    }}
                    className={`flex h-6 w-6 items-center justify-center rounded-md transition ${
                      theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                    }`}
                    style={{ color: theme.text }}
                  >
                    <Pencil className="h-3.5 w-3.5 shrink-0" />
                  </button>
                </Tooltip>
                <Tooltip
                  content={confirmDelete ? "再次点击确认删除" : "删除便签"}
                  side="left"
                >
                  <button
                    type="button"
                    aria-label={confirmDelete ? "再次点击确认删除" : "删除便签"}
                    onClick={() => void handleDelete()}
                    className={`flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] font-medium transition ${
                      confirmDelete
                        ? "bg-red-500/15 text-red-500 hover:bg-red-500/20"
                        : theme.isDark
                          ? "hover:bg-white/10"
                          : "hover:bg-black/8"
                    }`}
                    style={{
                      color: confirmDelete ? "#EF4444" : theme.text,
                    }}
                  >
                    <Trash2 className="h-3.5 w-3.5 shrink-0" />
                    {confirmDelete && <span>确认</span>}
                  </button>
                </Tooltip>
              </div>
            ) : (
              <div
                ref={menuPopoverRef}
                onDoubleClick={(e) => e.stopPropagation()}
                className="dn-popover-in absolute right-0 top-9 z-30 w-48 rounded-xl p-2 shadow-xl"
                style={{
                  backgroundColor: theme.bg,
                  border: `1px solid ${theme.border}`,
                  color: theme.text,
                }}
              >
                <div
                  className="px-1 pb-1.5 text-[10px] font-medium"
                  style={{ color: theme.muted }}
                >
                  主题颜色
                </div>
                <div className="flex items-center justify-between gap-1 px-1 pb-2">
                  {NOTE_COLORS.map((color) => (
                    <Tooltip
                      key={color}
                      content={NOTE_THEMES[color].label}
                      side="top"
                    >
                      <button
                        type="button"
                        aria-label={NOTE_THEMES[color].label}
                        onClick={() => void handleColorChange(color)}
                        className="h-5 w-5 rounded-full transition hover:scale-110"
                        style={{
                          backgroundColor: NOTE_THEMES[color].swatch,
                          outline:
                            color === note.meta.color
                              ? `2px solid ${theme.text}`
                              : "none",
                          outlineOffset: "1px",
                        }}
                      />
                    </Tooltip>
                  ))}
                </div>
                <div
                  className="my-1 h-px"
                  style={{ backgroundColor: theme.border }}
                />
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    resetDeleteConfirm();
                    beginTitleEdit();
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <Pencil className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">重命名</span>
                  </span>
                  <kbd
                    className="shrink-0 font-mono text-[10px]"
                    style={{ color: theme.muted }}
                  >
                    F2
                  </kbd>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    resetDeleteConfirm();
                    fireAndForget(cheatsheetBridge.openWindow());
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <BookOpen className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">语法与快捷键速查</span>
                  </span>
                  <kbd
                    className="shrink-0 font-mono text-[10px]"
                    style={{ color: theme.muted }}
                  >
                    {formatShortcutLabel("CmdOrCtrl+Slash") || "Ctrl+/"}
                  </kbd>
                </button>
                <button
                  type="button"
                  onClick={() => void handleDelete()}
                  className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    confirmDelete
                      ? "bg-red-500/15 text-red-500 hover:bg-red-500/20"
                      : theme.isDark
                        ? "hover:bg-white/10"
                        : "hover:bg-black/8"
                  }`}
                  style={{
                    color: confirmDelete ? "#EF4444" : theme.text,
                  }}
                >
                  <Trash2 className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">
                    {confirmDelete ? "再次点击确认删除" : "删除便签"}
                  </span>
                </button>
              </div>
            ))}
        </div>
      </header>

      {titleError && (
        <div
          role="alert"
          className="pointer-events-none absolute left-2 right-2 top-10 z-40 truncate rounded-md border border-red-300 bg-red-50/95 px-2.5 py-1 text-[11px] font-medium text-red-600 shadow-md"
          style={{
            animation: "daynote-title-error-in 140ms ease-out",
          }}
        >
          {titleError}
        </div>
      )}

      {/* Keep MarkdownEditor mounted even when collapsed or docked-hidden to preserve undo history & scroll */}
      <main
        className={
          note.meta.collapsed ? "hidden" : "min-h-0 flex-1 select-text"
        }
      >
        <MarkdownEditor
          ref={editorRef}
          key={note.meta.id}
          value={note.content}
          onChange={scheduleContentSave}
          onOpenLink={handleOpenLink}
          onOpenWikilink={handleOpenWikilink}
          noteTitles={noteTitles}
          onPasteImage={handlePasteImage}
          resolveImageSrc={handleResolveImageSrc}
          initialFoldedHeadings={note.meta.foldedHeadings}
          onFoldedHeadingsChange={handleFoldedHeadingsChange}
        />
      </main>

      {/* Solid bookmark-tag overlay when docked and hidden (Win32 SetWindowRgn clips to exact tag rect) */}
      {isDockedHidden && (
        <div
          aria-hidden="true"
          data-dock-handle="tag"
          onMouseDown={(e) => e.preventDefault()}
          className="pointer-events-auto absolute inset-0 z-40 cursor-pointer"
          style={{
            backgroundColor: isWindowsNativeClip ? theme.edgeColor : theme.bg,
          }}
        >
          {!isWindowsNativeClip && dockEdge === "left" && (
            <div
              className="absolute right-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.edgeColor,
                borderTopRightRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
          {!isWindowsNativeClip && dockEdge === "right" && (
            <div
              className="absolute left-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.edgeColor,
                borderTopLeftRadius: `${tagRadius}px`,
                borderBottomLeftRadius: `${tagRadius}px`,
              }}
            />
          )}
          {!isWindowsNativeClip && dockEdge === "top" && (
            <div
              className="absolute bottom-0"
              style={{
                height: `${tagThickness}px`,
                width: `${tagLength}px`,
                left: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateX(-50%)",
                backgroundColor: theme.edgeColor,
                borderBottomLeftRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
        </div>
      )}
    </div>
  );
}
