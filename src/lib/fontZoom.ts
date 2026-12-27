import { useCallback, useEffect, useRef, useState } from "react";

export type FontZoomKeyAction = "increase" | "decrease" | "reset";

export function clampFontSize(size: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, Math.round(size)));
}

export function resolveFontZoomKeyAction(event: {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  isComposing?: boolean;
}): FontZoomKeyAction | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.isComposing) {
    return null;
  }
  if (
    event.key === "+" ||
    event.key === "=" ||
    event.code === "Equal" ||
    event.code === "NumpadAdd"
  ) {
    return "increase";
  }
  if (
    event.key === "-" ||
    event.key === "_" ||
    event.code === "Minus" ||
    event.code === "NumpadSubtract"
  ) {
    return "decrease";
  }
  if (
    event.key === "0" ||
    event.code === "Digit0" ||
    event.code === "Numpad0"
  ) {
    return "reset";
  }
  return null;
}

export function resolveWheelFontDelta(event: {
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  deltaY: number;
}): -1 | 0 | 1 | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) {
    return null;
  }
  if (event.deltaY < 0) return 1;
  if (event.deltaY > 0) return -1;
  return 0;
}

export interface UseEditorFontZoomOptions {
  fontSize: number;
  min: number;
  max: number;
  defaultSize: number;
  disabled?: boolean;
  onChange: (nextSize: number) => void;
  onCommit: (nextSize: number) => void;
  debounceMs?: number;
}

export function useEditorFontZoom({
  fontSize,
  min,
  max,
  defaultSize,
  disabled = false,
  onChange,
  onCommit,
  debounceMs = 260,
}: UseEditorFontZoomOptions) {
  const [fontBadge, setFontBadge] = useState<string | null>(null);

  const latestSizeRef = useRef(fontSize);
  latestSizeRef.current = fontSize;
  const disabledRef = useRef(disabled);
  disabledRef.current = disabled;
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const onCommitRef = useRef(onCommit);
  onCommitRef.current = onCommit;

  const saveTimerRef = useRef<number | null>(null);
  const badgeTimerRef = useRef<number | null>(null);

  const showBadge = useCallback((size: number) => {
    setFontBadge(`${size}px`);
    if (badgeTimerRef.current !== null) {
      window.clearTimeout(badgeTimerRef.current);
    }
    badgeTimerRef.current = window.setTimeout(() => {
      badgeTimerRef.current = null;
      setFontBadge(null);
    }, 1050);
  }, []);

  const applyFontSize = useCallback(
    (nextRaw: number) => {
      const next = clampFontSize(nextRaw, min, max);
      latestSizeRef.current = next;
      onChangeRef.current(next);
      showBadge(next);

      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
      }
      saveTimerRef.current = window.setTimeout(() => {
        saveTimerRef.current = null;
        onCommitRef.current(next);
      }, debounceMs);
    },
    [debounceMs, max, min, showBadge]
  );

  const isSavePending = useCallback(() => saveTimerRef.current !== null, []);

  useEffect(() => {
    const onWheel = (event: WheelEvent) => {
      const delta = resolveWheelFontDelta(event);
      if (delta === null) return;
      event.preventDefault();
      if (disabledRef.current || delta === 0) return;
      applyFontSize(latestSizeRef.current + delta);
    };

    const onKeyDown = (event: KeyboardEvent) => {
      const action = resolveFontZoomKeyAction(event);
      if (action === null) return;
      event.preventDefault();
      event.stopPropagation();
      if (disabledRef.current) return;
      if (action === "increase") {
        applyFontSize(latestSizeRef.current + 1);
      } else if (action === "decrease") {
        applyFontSize(latestSizeRef.current - 1);
      } else {
        applyFontSize(defaultSize);
      }
    };

    window.addEventListener("wheel", onWheel, { passive: false });
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("keydown", onKeyDown, true);
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      if (badgeTimerRef.current !== null) {
        window.clearTimeout(badgeTimerRef.current);
        badgeTimerRef.current = null;
      }
    };
  }, [applyFontSize, defaultSize]);

  return { fontBadge, isSavePending };
}
