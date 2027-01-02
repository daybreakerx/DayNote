import {
  BookOpen,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  Merge,
  Pencil,
  Settings,
  SquarePlus,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { getNoteColorLabel, useI18n } from "../../lib/i18n";
import {
  NOTE_COLORS,
  NOTE_THEMES,
  type NoteColor,
  type NoteTheme,
} from "../../types/note";
import { useConfirmDelete } from "./useConfirmDelete";

export interface NoteMoreMenuContentProps {
  color: NoteColor;
  theme: NoteTheme;
  isMultiTab: boolean;
  collapsed: boolean;
  newNoteTabShortcut: string;
  cheatSheetShortcut: string;
  resetKey?: unknown;
  confirmDeleteTimeoutMs?: number;
  colorLabelTestId?: string;
  className?: string;
  onSelectColor: (color: NoteColor) => void;
  onRename: () => void;
  onNewTab: () => void;
  onToggleCollapse: () => void;
  onDetachTab: () => void;
  onMergeAll: () => void;
  onOpenCheatSheet: () => void;
  onOpenSettings: () => void;
  onConfirmDelete: () => void;
}

export function NoteMoreMenuContent({
  color,
  theme,
  isMultiTab,
  collapsed,
  newNoteTabShortcut,
  cheatSheetShortcut,
  resetKey,
  confirmDeleteTimeoutMs,
  colorLabelTestId = "note-popup-color-label",
  className,
  onSelectColor,
  onRename,
  onNewTab,
  onToggleCollapse,
  onDetachTab,
  onMergeAll,
  onOpenCheatSheet,
  onOpenSettings,
  onConfirmDelete,
}: NoteMoreMenuContentProps) {
  const { t, locale } = useI18n();
  const [hoveredColor, setHoveredColor] = useState<NoteColor | null>(null);
  const { confirmDelete, handleDeleteClick, resetConfirmDelete } =
    useConfirmDelete({
      resetKey,
      timeoutMs: confirmDeleteTimeoutMs,
    });

  const prevResetKeyRef = useRef(resetKey);
  useEffect(() => {
    if (Object.is(prevResetKeyRef.current, resetKey)) return;
    prevResetKeyRef.current = resetKey;
    setHoveredColor(null);
  }, [resetKey]);

  const hoverBg = theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8";
  const displayedColor = hoveredColor ?? color;

  const runAction = (action: () => void) => {
    resetConfirmDelete();
    action();
  };

  return (
    <div className={className ? `flex flex-col ${className}` : "flex flex-col"}>
      <div
        className="flex items-center justify-between gap-2 px-1 pb-1.5 text-[10px] font-medium"
        style={{ color: theme.muted }}
      >
        <span className="shrink-0">{t("note.themeColor")}</span>
        <span
          data-testid={colorLabelTestId}
          className="min-w-0 truncate text-right font-medium transition-colors"
          style={{ color: hoveredColor ? theme.text : theme.muted }}
        >
          {getNoteColorLabel(displayedColor, locale)}
        </span>
      </div>
      <div className="flex items-center justify-between gap-1 px-1 pb-2">
        {NOTE_COLORS.map((c) => (
          <button
            key={c}
            type="button"
            aria-label={getNoteColorLabel(c, locale)}
            aria-pressed={c === color}
            onMouseEnter={() => setHoveredColor(c)}
            onMouseLeave={() =>
              setHoveredColor((prev) => (prev === c ? null : prev))
            }
            onFocus={() => setHoveredColor(c)}
            onBlur={() =>
              setHoveredColor((prev) => (prev === c ? null : prev))
            }
            onClick={() => runAction(() => onSelectColor(c))}
            className="h-5 w-5 rounded-full transition hover:scale-110"
            style={{
              backgroundColor: NOTE_THEMES[c].swatch,
              outline: c === color ? `2px solid ${theme.text}` : "none",
              outlineOffset: "1px",
            }}
          />
        ))}
      </div>
      <div className="my-1 h-px" style={{ backgroundColor: theme.border }} />
      <button
        type="button"
        onClick={() => runAction(onRename)}
        className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
        style={{ color: theme.text }}
      >
        <span className="flex min-w-0 items-center gap-2">
          <Pencil className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{t("note.rename")}</span>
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
        onClick={() => runAction(onNewTab)}
        className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
        style={{ color: theme.text }}
      >
        <span className="flex min-w-0 items-center gap-2">
          <SquarePlus className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{t("note.newTab")}</span>
        </span>
        <kbd
          className="shrink-0 font-mono text-[10px]"
          style={{ color: theme.muted }}
        >
          {newNoteTabShortcut}
        </kbd>
      </button>
      {isMultiTab && (
        <>
          <button
            type="button"
            onClick={() => runAction(onToggleCollapse)}
            className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            {collapsed ? (
              <ChevronDown className="h-3.5 w-3.5 shrink-0" />
            ) : (
              <ChevronUp className="h-3.5 w-3.5 shrink-0" />
            )}
            <span className="truncate">
              {collapsed ? t("note.expandNote") : t("note.collapseNote")}
            </span>
          </button>
          <button
            type="button"
            onClick={() => runAction(onDetachTab)}
            className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <ExternalLink className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">{t("note.detachToWindow")}</span>
          </button>
        </>
      )}
      <button
        type="button"
        onClick={() => runAction(onMergeAll)}
        className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
        style={{ color: theme.text }}
      >
        <Merge className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{t("note.mergeAllNotes")}</span>
      </button>
      <button
        type="button"
        onClick={() => runAction(onOpenCheatSheet)}
        className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
        style={{ color: theme.text }}
      >
        <span className="flex min-w-0 items-center gap-2">
          <BookOpen className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{t("note.openCheatSheet")}</span>
        </span>
        <kbd
          className="shrink-0 font-mono text-[10px]"
          style={{ color: theme.muted }}
        >
          {cheatSheetShortcut}
        </kbd>
      </button>
      <button
        type="button"
        onClick={() => runAction(onOpenSettings)}
        className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
        style={{ color: theme.text }}
      >
        <Settings className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{t("note.openSettings")}</span>
      </button>
      <div className="my-1 h-px" style={{ backgroundColor: theme.border }} />
      <button
        type="button"
        onClick={() => handleDeleteClick(onConfirmDelete)}
        className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
          confirmDelete
            ? "bg-red-500/15 text-red-500 hover:bg-red-500/20"
            : hoverBg
        }`}
        style={{ color: confirmDelete ? "#EF4444" : theme.text }}
      >
        <Trash2 className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">
          {confirmDelete ? t("note.confirmDeleteAgain") : t("note.deleteNote")}
        </span>
      </button>
    </div>
  );
}
