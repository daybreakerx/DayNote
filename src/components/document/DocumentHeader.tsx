import type { EditorMode } from "@daybreakerx/markdown-editor/react";
import {
  BookOpen,
  Check,
  Copy,
  FileText,
  FolderOpen,
  ListTree,
  Minus,
  PencilLine,
  Save,
  Search,
  Square,
  X,
} from "lucide-react";
import { isTauriRuntime } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import type { DocumentSnapshot } from "../../types/document";
import { Tooltip } from "../ui/Tooltip";
import { DOC_THEME } from "./documentUtils";

export interface DocumentHeaderProps {
  snapshot: DocumentSnapshot | null;
  isDirty: boolean;
  saving: boolean;
  saveToast: string | null;
  mode: EditorMode;
  outlineOpen: boolean;
  findOpen: boolean;
  maximized: boolean;
  outlineShortcut: string;
  toggleModeShortcut: string;
  findShortcut: string;
  saveShortcut: string;
  onToggleOutline: () => void;
  onChangeMode: (mode: EditorMode) => void;
  onOpenFind: () => void;
  onSave: () => void;
  onRevealInFolder: () => void;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onRequestClose: () => void;
}

export function DocumentHeader({
  snapshot,
  isDirty,
  saving,
  saveToast,
  mode,
  outlineOpen,
  findOpen,
  maximized,
  outlineShortcut,
  toggleModeShortcut,
  findShortcut,
  saveShortcut,
  onToggleOutline,
  onChangeMode,
  onOpenFind,
  onSave,
  onRevealInFolder,
  onMinimize,
  onToggleMaximize,
  onRequestClose,
}: DocumentHeaderProps) {
  const { t } = useI18n();

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={() => {
        if (isTauriRuntime()) {
          onToggleMaximize();
        }
      }}
      className="flex h-11 shrink-0 select-none items-center justify-between gap-2 border-b pl-3.5 pr-2"
      style={{
        backgroundColor: DOC_THEME.headerBg,
        borderColor: DOC_THEME.border,
      }}
    >
      {/* Left: Outline toggle + File identity */}
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2">
        <Tooltip
          content={outlineOpen ? t("doc.outline.hide") : t("doc.outline.show")}
          shortcut={outlineShortcut}
          align="start"
        >
          <button
            type="button"
            aria-label={outlineOpen ? t("doc.outline.hide") : t("doc.outline.show")}
            aria-pressed={outlineOpen}
            onDoubleClick={(e) => e.stopPropagation()}
            onClick={onToggleOutline}
            className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition ${
              outlineOpen
                ? "bg-[#E8844E]/15 text-[#C86430]"
                : "text-[#7A725A] hover:bg-black/5 hover:text-[#23201A]"
            }`}
          >
            <ListTree className="h-3.5 w-3.5" />
          </button>
        </Tooltip>
        <FileText className="h-4 w-4 shrink-0" style={{ color: DOC_THEME.accent }} />
        <Tooltip content={snapshot?.filePath ?? ""} align="start">
          <div data-tauri-drag-region className="flex min-w-0 items-center gap-1.5">
            <span className="truncate text-[13px] font-semibold tracking-tight">
              {snapshot?.fileName ?? t("doc.loading")}
            </span>
            {isDirty && (
              <span
                role="img"
                className="h-2 w-2 shrink-0 rounded-full"
                style={{ backgroundColor: DOC_THEME.accent }}
                aria-label={t("doc.unsaved")}
              />
            )}
            {snapshot?.readOnly && (
              <span
                className="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                style={{
                  backgroundColor: "rgba(122, 114, 90, 0.14)",
                  color: DOC_THEME.muted,
                }}
              >
                {t("doc.readOnlyBadge")}
              </span>
            )}
          </div>
        </Tooltip>

        {snapshot && (
          <Tooltip content={t("doc.revealInFolder")}>
            <button
              type="button"
              aria-label={t("doc.revealInFolder")}
              onClick={onRevealInFolder}
              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          </Tooltip>
        )}
      </div>

      {/* Right: Mode switch, Find, Save, Window controls */}
      <div className="flex shrink-0 items-center gap-1.5">
        {saveToast && (
          <span
            className="mr-1 hidden items-center gap-1 text-[11px] font-medium sm:inline-flex"
            style={{ color: "#047857" }}
          >
            <Check className="h-3 w-3" />
            {saveToast}
          </span>
        )}

        {/* Edit / Reading segmented control */}
        <div
          role="group"
          aria-label={t("doc.modeSwitchAria")}
          className="inline-flex h-7 items-center gap-0.5 rounded-lg border p-0.5"
          style={{
            backgroundColor: "rgba(35, 32, 26, 0.075)",
            borderColor: DOC_THEME.borderStrong,
          }}
        >
          <Tooltip content={t("doc.modeEdit")} shortcut={toggleModeShortcut}>
            <button
              type="button"
              aria-pressed={mode === "live"}
              onClick={() => onChangeMode("live")}
              className={`inline-flex h-6 items-center gap-1 rounded-md px-2 text-[11.5px] transition ${
                mode === "live"
                  ? "bg-[#FDFCF8] font-semibold text-[#23201A] ring-1 ring-[#D6CEB8]/90 shadow-[0_1px_2px_rgba(35,32,26,0.14)]"
                  : "font-medium text-[#6B634E] hover:bg-white/40 hover:text-[#23201A]"
              }`}
            >
              <PencilLine className={`h-3 w-3 ${mode === "live" ? "text-[#E8844E]" : ""}`} />
              <span>{t("doc.modeEdit")}</span>
            </button>
          </Tooltip>
          <Tooltip content={t("doc.modeReading")} shortcut={toggleModeShortcut}>
            <button
              type="button"
              aria-pressed={mode === "reading"}
              onClick={() => onChangeMode("reading")}
              className={`inline-flex h-6 items-center gap-1 rounded-md px-2 text-[11.5px] transition ${
                mode === "reading"
                  ? "bg-[#FDFCF8] font-semibold text-[#23201A] ring-1 ring-[#D6CEB8]/90 shadow-[0_1px_2px_rgba(35,32,26,0.14)]"
                  : "font-medium text-[#6B634E] hover:bg-white/40 hover:text-[#23201A]"
              }`}
            >
              <BookOpen className={`h-3 w-3 ${mode === "reading" ? "text-[#E8844E]" : ""}`} />
              <span>{t("doc.modeReading")}</span>
            </button>
          </Tooltip>
        </div>

        <Tooltip content={t("doc.findButton")} shortcut={findShortcut}>
          <button
            type="button"
            aria-label={t("doc.findButton")}
            onClick={onOpenFind}
            className={`flex h-7 w-7 items-center justify-center rounded-lg transition ${
              findOpen
                ? "bg-[#E8844E]/15 text-[#C86430]"
                : "text-[#7A725A] hover:bg-black/5 hover:text-[#23201A]"
            }`}
          >
            <Search className="h-3.5 w-3.5" />
          </button>
        </Tooltip>

        {snapshot && !snapshot.readOnly && (
          <Tooltip content={t("doc.saveButton")} shortcut={saveShortcut}>
            <button
              type="button"
              aria-label={t("doc.saveButton")}
              disabled={!isDirty || saving}
              onClick={onSave}
              className={`inline-flex h-7 items-center gap-1 rounded-lg px-2 text-[11.5px] font-medium transition ${
                isDirty
                  ? "bg-[#E8844E] text-white shadow-xs hover:bg-[#DD763F]"
                  : "text-[#8B8269] hover:bg-black/5 disabled:opacity-55"
              }`}
            >
              <Save className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">
                {saving ? t("doc.saving") : t("doc.saveButton")}
              </span>
            </button>
          </Tooltip>
        )}

        <div className="mx-1 h-4 w-px" style={{ backgroundColor: DOC_THEME.borderStrong }} />

        <button
          type="button"
          aria-label={t("doc.minimize")}
          onClick={onMinimize}
          className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-black/6 hover:text-[#23201A]"
        >
          <Minus className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          aria-label={maximized ? t("doc.restore") : t("doc.maximize")}
          onClick={onToggleMaximize}
          className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-black/6 hover:text-[#23201A]"
        >
          {maximized ? <Copy className="h-3 w-3" /> : <Square className="h-3 w-3" />}
        </button>
        <button
          type="button"
          aria-label={t("common.close")}
          onClick={onRequestClose}
          className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-[#DC2626]/12 hover:text-[#B91C1C]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>
    </header>
  );
}
