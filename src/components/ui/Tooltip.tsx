import {
  type CSSProperties,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { isTauriRuntime, tooltipBridge } from "../../lib/bridge";

export type TooltipAlign = "start" | "center" | "end";
export type TooltipSide = "bottom" | "top" | "left" | "right";

interface TooltipProps {
  content: string;
  shortcut?: string | null;
  align?: TooltipAlign;
  side?: TooltipSide;
  delayMs?: number;
  disabled?: boolean;
  wrapperClassName?: string;
  shrinkable?: boolean;
  canOpen?: () => boolean;
  children: ReactNode;
}

const VIEWPORT_PADDING = 6;
const TOOLTIP_GAP = 6;
const COLLAPSED_VIEWPORT_HEIGHT_THRESHOLD = 76;

let nativeTooltipSupported: boolean | null = null;

function canUseNativeTooltip(): boolean {
  return (
    isTauriRuntime() &&
    nativeTooltipSupported !== false &&
    typeof window !== "undefined" &&
    window.innerHeight < COLLAPSED_VIEWPORT_HEIGHT_THRESHOLD
  );
}

export function Tooltip({
  content,
  shortcut,
  align = "center",
  side = "bottom",
  delayMs = 260,
  disabled = false,
  wrapperClassName,
  shrinkable = false,
  canOpen,
  children,
}: TooltipProps) {
  const [open, setOpen] = useState(false);
  const [coords, setCoords] = useState<{ left: number; top: number } | null>(
    null
  );
  const triggerRef = useRef<HTMLSpanElement | null>(null);
  const tooltipRef = useRef<HTMLSpanElement | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const nativeShownRef = useRef(false);
  const showTokenRef = useRef(0);
  const canOpenRef = useRef(canOpen);
  canOpenRef.current = canOpen;
  const tooltipId = useId();

  const clearTimer = useCallback(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const show = useCallback(() => {
    if (disabled || !content) return;
    clearTimer();
    const token = ++showTokenRef.current;
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      if (showTokenRef.current !== token) return;
      if (canOpenRef.current && !canOpenRef.current()) return;

      const triggerEl = triggerRef.current;
      if (canUseNativeTooltip() && triggerEl) {
        const rect = triggerEl.getBoundingClientRect();
        nativeShownRef.current = true;
        void tooltipBridge
          .showNativeTooltip({
            tooltipId,
            content,
            shortcut: shortcut || undefined,
            anchorX: rect.left,
            anchorWidth: rect.width,
            windowHeight: window.innerHeight,
            align,
            preferredSide: side,
          })
          .then((supported) => {
            if (!supported) {
              nativeTooltipSupported = false;
              nativeShownRef.current = false;
              if (showTokenRef.current === token) {
                setOpen(true);
              }
              return;
            }
            if (showTokenRef.current !== token) {
              nativeShownRef.current = false;
              void tooltipBridge.hideNativeTooltip(tooltipId);
            }
          });
        return;
      }

      setOpen(true);
    }, delayMs);
  }, [align, clearTimer, content, delayMs, disabled, shortcut, side, tooltipId]);

  const hide = useCallback(() => {
    clearTimer();
    showTokenRef.current += 1;
    setOpen(false);
    setCoords(null);
    if (nativeShownRef.current) {
      nativeShownRef.current = false;
      void tooltipBridge.hideNativeTooltip(tooltipId);
    }
  }, [clearTimer, tooltipId]);

  useEffect(() => {
    if (disabled) {
      hide();
    }
  }, [disabled, hide]);

  useEffect(() => {
    return () => {
      clearTimer();
      showTokenRef.current += 1;
      if (nativeShownRef.current) {
        nativeShownRef.current = false;
        void tooltipBridge.hideNativeTooltip(tooltipId);
      }
    };
  }, [clearTimer, tooltipId]);

  useEffect(() => {
    if (typeof window === "undefined") return;

    const handleWindowBlur = () => {
      clearTimer();
      showTokenRef.current += 1;
      setOpen(false);
      setCoords(null);
      if (nativeShownRef.current) {
        nativeShownRef.current = false;
        void tooltipBridge.hideNativeTooltip();
      }
    };

    const handleVisibilityChange = () => {
      if (document.visibilityState !== "visible") {
        handleWindowBlur();
      }
    };

    const handleResize = () => {
      if (nativeShownRef.current) {
        clearTimer();
        showTokenRef.current += 1;
        nativeShownRef.current = false;
        void tooltipBridge.hideNativeTooltip(tooltipId);
      }
    };

    window.addEventListener("blur", handleWindowBlur);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    window.addEventListener("resize", handleResize);
    return () => {
      window.removeEventListener("blur", handleWindowBlur);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
      window.removeEventListener("resize", handleResize);
    };
  }, [clearTimer, tooltipId]);

  useLayoutEffect(() => {
    if (!open || disabled || !content) return;
    const triggerEl = triggerRef.current;
    const tooltipEl = tooltipRef.current;
    if (!triggerEl || !tooltipEl) return;

    const triggerRect = triggerEl.getBoundingClientRect();
    const tipRect = tooltipEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const tipW = tipRect.width;
    const tipH = tipRect.height;

    const clampX = (x: number) => {
      const maxX = Math.max(VIEWPORT_PADDING, vw - tipW - VIEWPORT_PADDING);
      return Math.min(Math.max(x, VIEWPORT_PADDING), maxX);
    };
    const clampY = (y: number) => {
      const maxY = Math.max(VIEWPORT_PADDING, vh - tipH - VIEWPORT_PADDING);
      return Math.min(Math.max(y, VIEWPORT_PADDING), maxY);
    };

    const spaceBelow = vh - triggerRect.bottom - VIEWPORT_PADDING;
    const spaceAbove = triggerRect.top - VIEWPORT_PADDING;
    const canFitBottom = spaceBelow >= tipH + TOOLTIP_GAP;
    const canFitTop = spaceAbove >= tipH + TOOLTIP_GAP;

    let effectiveSide: TooltipSide = side;
    if (side === "bottom" && !canFitBottom) {
      if (canFitTop) {
        effectiveSide = "top";
      } else {
        // Collapsed / very short window (e.g. 44px bar): place beside trigger horizontally.
        const spaceLeft = triggerRect.left - VIEWPORT_PADDING;
        const spaceRight = vw - triggerRect.right - VIEWPORT_PADDING;
        effectiveSide = spaceLeft >= spaceRight ? "left" : "right";
      }
    } else if (side === "top" && !canFitTop) {
      if (canFitBottom) {
        effectiveSide = "bottom";
      } else {
        const spaceLeft = triggerRect.left - VIEWPORT_PADDING;
        const spaceRight = vw - triggerRect.right - VIEWPORT_PADDING;
        effectiveSide = spaceLeft >= spaceRight ? "left" : "right";
      }
    }

    let left = VIEWPORT_PADDING;
    let top = VIEWPORT_PADDING;

    if (effectiveSide === "bottom" || effectiveSide === "top") {
      if (align === "start") {
        left = triggerRect.left;
      } else if (align === "end") {
        left = triggerRect.right - tipW;
      } else {
        left = triggerRect.left + triggerRect.width / 2 - tipW / 2;
      }
      left = clampX(left);
      top =
        effectiveSide === "bottom"
          ? triggerRect.bottom + TOOLTIP_GAP
          : triggerRect.top - tipH - TOOLTIP_GAP;
      top = clampY(top);
    } else {
      left =
        effectiveSide === "left"
          ? triggerRect.left - tipW - TOOLTIP_GAP
          : triggerRect.right + TOOLTIP_GAP;
      left = clampX(left);
      top = clampY(triggerRect.top + triggerRect.height / 2 - tipH / 2);
    }

    setCoords({ left: Math.round(left), top: Math.round(top) });
  }, [align, content, disabled, open, shortcut, side]);

  const floatingStyle: CSSProperties = coords
    ? {
        position: "fixed",
        left: `${coords.left}px`,
        top: `${coords.top}px`,
        visibility: "visible",
      }
    : {
        position: "fixed",
        left: 0,
        top: 0,
        visibility: "hidden",
      };

  return (
    <span
      ref={triggerRef}
      className={`relative inline-flex ${
        shrinkable ? "min-w-0 flex-1 shrink" : "shrink-0"
      } ${wrapperClassName ?? ""}`.trim()}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={show}
      onBlur={hide}
      onMouseDown={hide}
      aria-describedby={open ? tooltipId : undefined}
    >
      {children}
      {open && !disabled && content && (
        <span
          ref={tooltipRef}
          id={tooltipId}
          role="tooltip"
          style={floatingStyle}
          className={`pointer-events-none z-50 flex items-center gap-1.5 rounded-lg border border-white/10 bg-[#26231E]/95 px-2.5 py-1 text-[11px] font-medium leading-tight text-[#FBF7EC] shadow-[0_6px_18px_rgba(24,20,14,0.28)] backdrop-blur-sm ${
            content.includes("\n")
              ? "max-w-[min(480px,calc(100vw-12px))] whitespace-pre-wrap break-words font-mono text-[10.5px] leading-relaxed"
              : "max-w-[min(230px,calc(100vw-12px))] whitespace-nowrap"
          }`}
        >
          <span className={content.includes("\n") ? "" : "truncate"}>{content}</span>
          {shortcut && (
            <kbd className="shrink-0 rounded bg-white/14 px-1.5 py-0.5 font-mono text-[10px] font-normal tracking-tight text-[#F6E8B8]">
              {shortcut}
            </kbd>
          )}
        </span>
      )}
    </span>
  );
}
