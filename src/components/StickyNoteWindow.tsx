import { ChevronDown, ChevronUp, Palette, Pin, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { noteBridge } from "../lib/bridge";
import {
  NOTE_COLORS,
  NOTE_THEMES,
  type Note,
  type NoteColor,
} from "../types/note";
import { MarkdownEditor } from "./MarkdownEditor";

interface StickyNoteWindowProps {
  initialNote: Note;
}

export function StickyNoteWindow({ initialNote }: StickyNoteWindowProps) {
  const [note, setNote] = useState<Note>(initialNote);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const expandedHeightRef = useRef<number>(Math.max(initialNote.meta.height, 260));

  const theme = NOTE_THEMES[note.meta.color] ?? NOTE_THEMES.yellow;

  const scheduleContentSave = useCallback(
    (nextContent: string) => {
      setNote((prev) => ({ ...prev, content: nextContent }));
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      saveTimerRef.current = setTimeout(() => {
        void noteBridge.patchNote(note.meta.id, { content: nextContent });
      }, 300);
    },
    [note.meta.id]
  );

  useEffect(() => {
    let unsub: (() => void) | undefined;
    void noteBridge
      .subscribeGeometry((geom) => {
        if (!note.meta.collapsed) {
          expandedHeightRef.current = Math.max(geom.height, 220);
        }
        void noteBridge.patchNote(note.meta.id, {
          x: geom.x,
          y: geom.y,
          width: geom.width,
          height: note.meta.collapsed ? expandedHeightRef.current : geom.height,
        });
      })
      .then((fn) => {
        unsub = fn;
      });
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      unsub?.();
    };
  }, [note.meta.collapsed, note.meta.id]);

  const handleNewNote = async () => {
    await noteBridge.createNote({
      color: note.meta.color,
      x: note.meta.x + 28,
      y: note.meta.y + 28,
    });
  };

  const handleTogglePin = async () => {
    const pinned = !note.meta.pinned;
    const updated = await noteBridge.patchNote(note.meta.id, { pinned });
    setNote(updated);
  };

  const handleToggleCollapse = async () => {
    const collapsed = !note.meta.collapsed;
    const updated = await noteBridge.patchNote(note.meta.id, { collapsed });
    setNote(updated);
    await noteBridge.setWindowHeight(
      updated.meta.width,
      collapsed ? 44 : expandedHeightRef.current
    );
  };

  const handleColorChange = async (color: NoteColor) => {
    setPaletteOpen(false);
    const updated = await noteBridge.patchNote(note.meta.id, { color });
    setNote(updated);
  };

  const handleDelete = async () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      setTimeout(() => setConfirmDelete(false), 2500);
      return;
    }
    await noteBridge.deleteNote(note.meta.id);
  };

  const firstLineTitle =
    note.content
      .split("\n")
      .map((l) => l.replace(/^#+\s*/, "").trim())
      .find(Boolean) ?? "新便签";

  return (
    <div
      className="flex h-screen w-screen flex-col overflow-hidden select-none"
      style={{
        backgroundColor: theme.bg,
        color: theme.text,
        border: `1px solid ${theme.border}`,
      }}
    >
      {/* Frameless drag header */}
      <header
        data-tauri-drag-region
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
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10"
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

        <div className="relative flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            onClick={() => setPaletteOpen((v) => !v)}
            title="切换便签配色"
            className="flex h-7 w-7 items-center justify-center rounded-md transition hover:bg-black/10"
          >
            <Palette className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={() => void handleTogglePin()}
            title={note.meta.pinned ? "取消置顶" : "窗口置顶"}
            className="flex h-7 w-7 items-center justify-center rounded-md transition hover:bg-black/10"
            style={{
              backgroundColor: note.meta.pinned ? "rgba(0,0,0,0.14)" : undefined,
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
            className="flex h-7 w-7 items-center justify-center rounded-md transition hover:bg-black/10"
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
              color: confirmDelete ? "#DC2626" : undefined,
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

      {/* Live Preview Markdown Editor */}
      {!note.meta.collapsed && (
        <main className="min-h-0 flex-1 select-text">
          <MarkdownEditor
            key={note.meta.id}
            value={note.content}
            onChange={scheduleContentSave}
          />
        </main>
      )}
    </div>
  );
}
