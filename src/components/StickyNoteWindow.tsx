import {
  ChevronDown,
  ChevronUp,
  Palette,
  PanelLeftClose,
  PanelRightClose,
  PanelTopClose,
  Pin,
  Plus,
  Trash2,
} from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { noteBridge } from "../lib/bridge";
import {
  NOTE_COLORS,
  NOTE_THEMES,
  type DockEdge,
  type DockStatePayload,
  type DockVisualState,
  type Note,
  type NoteColor,
} from "../types/note";
import { MarkdownEditor } from "./MarkdownEditor";

interface StickyNoteWindowProps {
  initialNote: Note;
  initialDockState?: DockStatePayload;
}

const DOCK_EDGE_LABEL: Record<DockEdge, string> = {
  left: "左侧",
  right: "右侧",
  top: "顶部",
};

export function StickyNoteWindow({
  initialNote,
  initialDockState,
}: StickyNoteWindowProps) {
  const [note, setNote] = useState<Note>(initialNote);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [dockVisualState, setDockVisualState] = useState<DockVisualState>(
    initialDockState?.visualState ??
      (initialNote.meta.dockEdge ? "expanded" : "normal")
  );

  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const confirmTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingContentRef = useRef<string | null>(null);
  const deletingRef = useRef(false);
  const lastActivitySentRef = useRef(0);
  const paletteContainerRef = useRef<HTMLDivElement | null>(null);
  const expandedHeightRef = useRef<number>(Math.max(initialNote.meta.height, 260));
  const hasInitialDockStateRef = useRef(Boolean(initialDockState));

  const theme = NOTE_THEMES[note.meta.color] ?? NOTE_THEMES.yellow;
  const dockEdge = note.meta.dockEdge ?? null;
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
      void noteBridge.patchNote(note.meta.id, { content: pending });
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
          void noteBridge.patchNote(note.meta.id, { content: payload });
        }
      }, 300);
    },
    [note.meta.id]
  );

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
    };
  }, [flushContentSave]);

  // Sync dock state from Rust DockManager (single source of truth)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    if (!hasInitialDockStateRef.current) {
      void noteBridge.getDockState(note.meta.id).then((state) => {
        if (!mounted) return;
        setDockVisualState(state.visualState);
        setNote((prev) =>
          prev.meta.dockEdge === state.dockEdge
            ? prev
            : { ...prev, meta: { ...prev.meta, dockEdge: state.dockEdge } }
        );
      });
    } else {
      hasInitialDockStateRef.current = false;
    }

    void noteBridge
      .subscribeDockState(note.meta.id, (payload) => {
        if (!mounted) return;
        setDockVisualState(payload.visualState);
        setNote((prev) =>
          prev.meta.dockEdge === payload.dockEdge
            ? prev
            : { ...prev, meta: { ...prev.meta, dockEdge: payload.dockEdge } }
        );
      })
      .then((fn) => {
        if (!mounted) {
          fn();
        } else {
          unsub = fn;
        }
      });

    return () => {
      mounted = false;
      unsub?.();
    };
  }, [note.meta.id]);

  // Keep docked window open while palette popover is visible
  useEffect(() => {
    void noteBridge.notifyNoteActivity(note.meta.id, false, paletteOpen);
  }, [note.meta.id, paletteOpen]);

  // Close palette on outside click; handle Esc (close palette, or quick-hide docked note)
  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      if (
        paletteOpen &&
        paletteContainerRef.current &&
        !paletteContainerRef.current.contains(e.target as Node)
      ) {
        setPaletteOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (paletteOpen) {
        setPaletteOpen(false);
      } else if (confirmDelete) {
        setConfirmDelete(false);
      } else if (dockEdge && dockVisualState === "expanded") {
        void noteBridge.hideDockedNote(note.meta.id);
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [confirmDelete, dockEdge, dockVisualState, note.meta.id, paletteOpen]);

  const handleNewNote = async () => {
    await noteBridge.createNote({
      color: note.meta.color,
      anchorNoteId: note.meta.id,
    });
  };

  const handleTogglePin = async () => {
    const pinned = !note.meta.pinned;
    const updated = await noteBridge.patchNote(note.meta.id, { pinned });
    setNote((prev) => ({ ...prev, meta: updated.meta }));
  };

  const handleToggleDock = async () => {
    const updated = await noteBridge.toggleNoteDock(note.meta.id);
    setNote((prev) => ({ ...prev, meta: updated.meta }));
    setDockVisualState(updated.meta.dockEdge ? "expanded" : "normal");
  };

  const handleToggleCollapse = async () => {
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
    setPaletteOpen(false);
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
    if (confirmTimerRef.current) {
      clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = null;
    }
    await noteBridge.deleteNote(note.meta.id);
  };

  const handleOpenLink = useCallback((url: string) => {
    void noteBridge.openExternalUrl(url);
  }, []);

  const firstLineTitle =
    note.content
      .split("\n")
      .map((l) => l.replace(/^#+\s*/, "").trim())
      .find(Boolean) ?? "新便签";

  const themeVars = {
    backgroundColor: theme.bg,
    color: theme.text,
    border: `1px solid ${theme.border}`,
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
  } as CSSProperties;

  const DockIcon =
    dockEdge === "left"
      ? PanelLeftClose
      : dockEdge === "top"
        ? PanelTopClose
        : PanelRightClose;

  const dockTitle = dockEdge
    ? `已贴靠${DOCK_EDGE_LABEL[dockEdge]}（鼠标移开自动隐藏，点击取消贴边）`
    : "贴边隐藏（也可直接拖至屏幕左/右/上边缘自动吸附）";

  const isDockedHidden = dockVisualState === "hidden" && dockEdge !== null;

  return (
    <div
      className="relative flex h-screen w-screen flex-col overflow-hidden select-none"
      style={themeVars}
    >
      {/* Frameless drag header (double-click to collapse/expand) */}
      <header
        data-tauri-drag-region
        onDoubleClick={(e) => {
          if ((e.target as HTMLElement).closest("button")) return;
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
          <button
            type="button"
            onClick={() => void handleNewNote()}
            title="新建便签 (Ctrl+Alt+N)"
            className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition ${btnHoverClass}`}
          >
            <Plus className="h-4 w-4" />
          </button>
          {note.meta.collapsed && (
            <span
              data-tauri-drag-region
              className="truncate text-xs font-medium opacity-80"
            >
              {firstLineTitle}
            </span>
          )}
        </div>

        <div
          ref={paletteContainerRef}
          className="relative flex shrink-0 items-center gap-0.5"
        >
          <button
            type="button"
            onClick={() => setPaletteOpen((v) => !v)}
            title="切换便签配色"
            className={`flex h-7 w-7 items-center justify-center rounded-md transition ${btnHoverClass}`}
            style={{
              backgroundColor: paletteOpen ? activeBtnBg : undefined,
            }}
          >
            <Palette className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={() => void handleToggleDock()}
            title={dockTitle}
            className={`flex h-7 w-7 items-center justify-center rounded-md transition ${btnHoverClass}`}
            style={{
              backgroundColor: dockEdge ? activeBtnBg : undefined,
            }}
          >
            <DockIcon className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={() => void handleTogglePin()}
            title={note.meta.pinned ? "取消置顶" : "窗口置顶"}
            className={`flex h-7 w-7 items-center justify-center rounded-md transition ${btnHoverClass}`}
            style={{
              backgroundColor: note.meta.pinned ? activeBtnBg : undefined,
            }}
          >
            <Pin
              className="h-3.5 w-3.5"
              style={{
                transform: note.meta.pinned ? "rotate(0deg)" : "rotate(45deg)",
              }}
            />
          </button>

          <button
            type="button"
            onClick={() => void handleToggleCollapse()}
            title={note.meta.collapsed ? "展开便签" : "折叠便签"}
            className={`flex h-7 w-7 items-center justify-center rounded-md transition ${btnHoverClass}`}
          >
            {note.meta.collapsed ? (
              <ChevronDown className="h-4 w-4" />
            ) : (
              <ChevronUp className="h-4 w-4" />
            )}
          </button>

          <button
            type="button"
            onClick={() => void handleDelete()}
            title={confirmDelete ? "再次点击确认删除" : "删除便签"}
            className="flex h-7 items-center justify-center rounded-md px-1.5 text-xs transition hover:bg-red-500/20"
            style={{
              color: confirmDelete ? "#EF4444" : undefined,
            }}
          >
            <Trash2 className="h-3.5 w-3.5" />
            {confirmDelete && <span className="ml-1 font-medium">确认</span>}
          </button>

          {paletteOpen && (
            <div
              className="absolute right-0 top-9 z-30 flex items-center gap-1.5 rounded-lg p-2 shadow-lg"
              style={{
                backgroundColor: theme.bg,
                border: `1px solid ${theme.border}`,
              }}
            >
              {NOTE_COLORS.map((c) => (
                <button
                  key={c}
                  type="button"
                  title={NOTE_THEMES[c].label}
                  onClick={() => void handleColorChange(c)}
                  className="h-5 w-5 rounded-full transition hover:scale-110"
                  style={{
                    backgroundColor: NOTE_THEMES[c].swatch,
                    outline:
                      c === note.meta.color ? `2px solid ${theme.text}` : "none",
                    outlineOffset: "1px",
                  }}
                />
              ))}
            </div>
          )}
        </div>
      </header>

      {/* Keep MarkdownEditor mounted even when collapsed or docked-hidden to preserve undo history & scroll */}
      <main
        className={
          note.meta.collapsed ? "hidden" : "min-h-0 flex-1 select-text"
        }
      >
        <MarkdownEditor
          key={note.meta.id}
          value={note.content}
          onChange={scheduleContentSave}
          onOpenLink={handleOpenLink}
        />
      </main>

      {/* Sleek exposed peek-strip overlay when window is docked and slid into the screen edge */}
      {isDockedHidden && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 z-40"
          style={{ backgroundColor: theme.headerBg }}
        >
          {dockEdge === "left" && (
            <div className="absolute right-0 top-0 flex h-full w-2.5 items-center justify-center">
              <div
                className="h-14 w-1 rounded-full opacity-85"
                style={{ backgroundColor: theme.accent }}
              />
            </div>
          )}
          {dockEdge === "right" && (
            <div className="absolute left-0 top-0 flex h-full w-2.5 items-center justify-center">
              <div
                className="h-14 w-1 rounded-full opacity-85"
                style={{ backgroundColor: theme.accent }}
              />
            </div>
          )}
          {dockEdge === "top" && (
            <div className="absolute bottom-0 left-0 flex h-2.5 w-full items-center justify-center">
              <div
                className="h-1 w-16 rounded-full opacity-85"
                style={{ backgroundColor: theme.accent }}
              />
            </div>
          )}
        </div>
      )}
    </div>
  );
}
