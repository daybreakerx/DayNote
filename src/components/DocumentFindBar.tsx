import {
  CaseSensitive,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Replace,
  ReplaceAll,
  X,
} from "lucide-react";
import { useEffect, useRef } from "react";
import { useI18n } from "../lib/i18n";
import { Tooltip } from "./Tooltip";

interface DocumentFindBarProps {
  query: string;
  onQueryChange: (next: string) => void;
  replacement: string;
  onReplacementChange: (next: string) => void;
  caseSensitive: boolean;
  onToggleCaseSensitive: () => void;
  replaceExpanded: boolean;
  onToggleReplaceExpanded: () => void;
  canReplace: boolean;
  matchCount: number;
  activeIndex: number;
  onPrev: () => void;
  onNext: () => void;
  onReplaceCurrent: () => void;
  onReplaceAll: () => void;
  onClose: () => void;
  focusNonce: number;
}

export function DocumentFindBar({
  query,
  onQueryChange,
  replacement,
  onReplacementChange,
  caseSensitive,
  onToggleCaseSensitive,
  replaceExpanded,
  onToggleReplaceExpanded,
  canReplace,
  matchCount,
  activeIndex,
  onPrev,
  onNext,
  onReplaceCurrent,
  onReplaceAll,
  onClose,
  focusNonce,
}: DocumentFindBarProps) {
  const { t } = useI18n();
  const findInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const input = findInputRef.current;
    if (!input) return;
    input.focus();
    input.select();
  }, [focusNonce]);

  const countLabel =
    query.length === 0
      ? ""
      : matchCount === 0
        ? t("doc.find.noMatches")
        : `${activeIndex + 1} / ${matchCount}`;

  return (
    <div
      className="dn-popover-in absolute right-5 top-3 z-30 flex flex-col gap-1.5 rounded-xl border p-2 shadow-[0_8px_24px_rgba(35,32,26,0.12)]"
      style={{
        backgroundColor: "#FDFCF8",
        borderColor: "#E2DAC6",
        color: "#23201A",
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
      }}
    >
      {/* Find row */}
      <div className="flex items-center gap-1">
        {canReplace && (
          <Tooltip
            content={
              replaceExpanded
                ? t("doc.find.hideReplace")
                : t("doc.find.showReplace")
            }
          >
            <button
              type="button"
              aria-label={t("doc.find.showReplace")}
              onClick={onToggleReplaceExpanded}
              className="flex h-7 w-6 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
            >
              {replaceExpanded ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
            </button>
          </Tooltip>
        )}

        <div
          className="flex h-7 items-center gap-1 rounded-lg border px-2 focus-within:border-[#E8844E]"
          style={{
            backgroundColor: "#FFFFFF",
            borderColor: "#DFD7C3",
          }}
        >
          <input
            ref={findInputRef}
            type="text"
            value={query}
            onChange={(e) => onQueryChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                if (e.shiftKey) {
                  onPrev();
                } else {
                  onNext();
                }
              }
            }}
            placeholder={t("doc.find.placeholder")}
            aria-label={t("doc.find.placeholder")}
            className="w-44 bg-transparent text-xs text-[#23201A] placeholder:text-[#A79E80] focus:outline-none"
          />
          {countLabel && (
            <span
              className="shrink-0 font-mono text-[10.5px]"
              style={{
                color: matchCount === 0 ? "#B91C1C" : "#7A725A",
              }}
            >
              {countLabel}
            </span>
          )}
        </div>

        <Tooltip content={t("doc.find.caseSensitive")}>
          <button
            type="button"
            aria-pressed={caseSensitive}
            aria-label={t("doc.find.caseSensitive")}
            onClick={onToggleCaseSensitive}
            className={`flex h-7 w-7 items-center justify-center rounded-md transition ${
              caseSensitive
                ? "bg-[#E8844E]/15 text-[#C86430]"
                : "text-[#7A725A] hover:bg-black/5 hover:text-[#23201A]"
            }`}
          >
            <CaseSensitive className="h-4 w-4" />
          </button>
        </Tooltip>

        <Tooltip content={t("doc.find.prev")} shortcut="Shift+Enter">
          <button
            type="button"
            aria-label={t("doc.find.prev")}
            disabled={matchCount === 0}
            onClick={onPrev}
            className="flex h-7 w-7 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-35"
          >
            <ChevronUp className="h-4 w-4" />
          </button>
        </Tooltip>

        <Tooltip content={t("doc.find.next")} shortcut="Enter">
          <button
            type="button"
            aria-label={t("doc.find.next")}
            disabled={matchCount === 0}
            onClick={onNext}
            className="flex h-7 w-7 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-35"
          >
            <ChevronDown className="h-4 w-4" />
          </button>
        </Tooltip>

        <Tooltip content={t("common.close")} shortcut="Esc">
          <button
            type="button"
            aria-label={t("common.close")}
            onClick={onClose}
            className="flex h-7 w-7 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </Tooltip>
      </div>

      {/* Replace row (live edit mode only) */}
      {canReplace && replaceExpanded && (
        <div className="flex items-center gap-1 pl-7">
          <div
            className="flex h-7 items-center rounded-lg border px-2 focus-within:border-[#E8844E]"
            style={{
              backgroundColor: "#FFFFFF",
              borderColor: "#DFD7C3",
            }}
          >
            <input
              type="text"
              value={replacement}
              onChange={(e) => onReplacementChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  onReplaceCurrent();
                }
              }}
              placeholder={t("doc.find.replacePlaceholder")}
              aria-label={t("doc.find.replacePlaceholder")}
              className="w-44 bg-transparent text-xs text-[#23201A] placeholder:text-[#A79E80] focus:outline-none"
            />
          </div>

          <Tooltip content={t("doc.find.replaceOne")}>
            <button
              type="button"
              aria-label={t("doc.find.replaceOne")}
              disabled={matchCount === 0}
              onClick={onReplaceCurrent}
              className="flex h-7 w-7 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-35"
            >
              <Replace className="h-3.5 w-3.5" />
            </button>
          </Tooltip>

          <Tooltip content={t("doc.find.replaceAll")}>
            <button
              type="button"
              aria-label={t("doc.find.replaceAll")}
              disabled={matchCount === 0}
              onClick={onReplaceAll}
              className="flex h-7 w-7 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-35"
            >
              <ReplaceAll className="h-3.5 w-3.5" />
            </button>
          </Tooltip>
        </div>
      )}
    </div>
  );
}
