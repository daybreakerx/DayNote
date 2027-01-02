import {
  CaseSensitive,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  GripVertical,
  Replace,
  ReplaceAll,
  X,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { useI18n } from "../../lib/i18n";
import { Tooltip } from "../ui/Tooltip";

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
  containerRef?: RefObject<HTMLElement | null>;
}

const FIND_BAR_EDGE_PADDING = 8;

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
  containerRef,
}: DocumentFindBarProps) {
  const { t } = useI18n();
  const findInputRef = useRef<HTMLInputElement | null>(null);
  const barRef = useRef<HTMLDivElement | null>(null);
  const [offset, setOffset] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const offsetRef = useRef(offset);
  offsetRef.current = offset;
  const dragCleanupRef = useRef<(() => void) | null>(null);

  useEffect(() => {
    const input = findInputRef.current;
    if (!input) return;
    input.focus();
    input.select();
  }, [focusNonce]);

  const clampOffsetToContainer = useCallback(
    (rawX: number, rawY: number) => {
      const bar = barRef.current;
      const container = containerRef?.current;
      if (!bar || !container) {
        return { x: Math.round(rawX), y: Math.round(rawY) };
      }
      const barRect = bar.getBoundingClientRect();
      const containerRect = container.getBoundingClientRect();
      if (containerRect.width <= 0 || containerRect.height <= 0) {
        return { x: Math.round(rawX), y: Math.round(rawY) };
      }
      const current = offsetRef.current;
      const baseLeft = barRect.left - containerRect.left - current.x;
      const baseTop = barRect.top - containerRect.top - current.y;
      const maxLeft = Math.max(
        FIND_BAR_EDGE_PADDING,
        containerRect.width - barRect.width - FIND_BAR_EDGE_PADDING
      );
      const maxTop = Math.max(
        FIND_BAR_EDGE_PADDING,
        containerRect.height - barRect.height - FIND_BAR_EDGE_PADDING
      );
      const minX = FIND_BAR_EDGE_PADDING - baseLeft;
      const maxX = maxLeft - baseLeft;
      const minY = FIND_BAR_EDGE_PADDING - baseTop;
      const maxY = maxTop - baseTop;
      return {
        x: Math.round(Math.min(maxX, Math.max(minX, rawX))),
        y: Math.round(Math.min(maxY, Math.max(minY, rawY))),
      };
    },
    [containerRef]
  );

  // Re-clamp dragged bar if the window/container resizes or replace row toggles height.
  useEffect(() => {
    const reclamp = () => {
      const current = offsetRef.current;
      if (current.x === 0 && current.y === 0) return;
      const clamped = clampOffsetToContainer(current.x, current.y);
      if (clamped.x !== current.x || clamped.y !== current.y) {
        setOffset(clamped);
      }
    };
    const raf = window.requestAnimationFrame(reclamp);
    window.addEventListener("resize", reclamp);
    const container = containerRef?.current;
    let observer: ResizeObserver | null = null;
    if (container && typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(reclamp);
      observer.observe(container);
    }
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("resize", reclamp);
      observer?.disconnect();
    };
  }, [clampOffsetToContainer, containerRef, replaceExpanded]);

  useEffect(() => {
    return () => {
      dragCleanupRef.current?.();
      dragCleanupRef.current = null;
    };
  }, []);

  const handleBarPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return;
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          "input, button, textarea, select, a, [contenteditable='true']"
        )
      ) {
        return;
      }
      event.preventDefault();
      dragCleanupRef.current?.();

      const startClientX = event.clientX;
      const startClientY = event.clientY;
      const startOffset = offsetRef.current;
      setDragging(true);

      const onPointerMove = (moveEvent: PointerEvent) => {
        const dx = moveEvent.clientX - startClientX;
        const dy = moveEvent.clientY - startClientY;
        const next = clampOffsetToContainer(startOffset.x + dx, startOffset.y + dy);
        setOffset(next);
      };

      const finish = () => {
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", finish);
        window.removeEventListener("pointercancel", finish);
        dragCleanupRef.current = null;
        setDragging(false);
      };

      dragCleanupRef.current = finish;
      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", finish);
      window.addEventListener("pointercancel", finish);
    },
    [clampOffsetToContainer]
  );

  const countLabel =
    query.length === 0
      ? ""
      : matchCount === 0
        ? t("doc.find.noMatches")
        : `${activeIndex + 1} / ${matchCount}`;

  return (
    <div
      ref={barRef}
      className="absolute right-5 top-3 z-30"
      style={{
        transform: `translate3d(${offset.x}px, ${offset.y}px, 0)`,
      }}
    >
      <div
        className={`dn-popover-in flex flex-col gap-1.5 rounded-xl border p-2 shadow-[0_8px_24px_rgba(35,32,26,0.12)] select-none ${
          dragging ? "cursor-grabbing" : "cursor-grab"
        }`}
        style={{
          backgroundColor: "#FDFCF8",
          borderColor: "#E2DAC6",
          color: "#23201A",
        }}
        onPointerDown={handleBarPointerDown}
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
          <Tooltip content={t("doc.find.dragTooltip")} align="start">
            <div
              data-find-drag-handle="true"
              aria-hidden="true"
              onDoubleClick={(e) => {
                e.stopPropagation();
                setOffset({ x: 0, y: 0 });
              }}
              className="flex h-7 w-4 shrink-0 cursor-grab items-center justify-center rounded-md text-[#A59D86] transition hover:bg-black/5 hover:text-[#7A725A] active:cursor-grabbing"
            >
              <GripVertical className="h-3.5 w-3.5" />
            </div>
          </Tooltip>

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
        <div className="flex items-center gap-1 pl-12">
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
    </div>
  );
}
