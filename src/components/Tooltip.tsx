import {
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";

export type TooltipAlign = "start" | "center" | "end";
export type TooltipSide = "bottom" | "top";

interface TooltipProps {
  content: string;
  shortcut?: string | null;
  align?: TooltipAlign;
  side?: TooltipSide;
  delayMs?: number;
  disabled?: boolean;
  children: ReactNode;
}

export function Tooltip({
  content,
  shortcut,
  align = "center",
  side = "bottom",
  delayMs = 260,
  disabled = false,
  children,
}: TooltipProps) {
  const [open, setOpen] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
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
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      setOpen(true);
    }, delayMs);
  }, [clearTimer, content, delayMs, disabled]);

  const hide = useCallback(() => {
    clearTimer();
    setOpen(false);
  }, [clearTimer]);

  useEffect(() => {
    if (disabled) {
      hide();
    }
  }, [disabled, hide]);

  useEffect(() => clearTimer, [clearTimer]);

  const sideClass =
    side === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5";
  const alignClass =
    align === "start"
      ? "left-0"
      : align === "end"
        ? "right-0"
        : "left-1/2 -translate-x-1/2";

  return (
    <span
      className="relative inline-flex shrink-0"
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
          id={tooltipId}
          role="tooltip"
          className={`pointer-events-none absolute z-50 flex max-w-[230px] items-center gap-1.5 whitespace-nowrap rounded-lg border border-white/10 bg-[#26231E]/95 px-2.5 py-1 text-[11px] font-medium leading-tight text-[#FBF7EC] shadow-[0_6px_18px_rgba(24,20,14,0.28)] backdrop-blur-sm ${sideClass} ${alignClass}`}
        >
          <span className="truncate">{content}</span>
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
