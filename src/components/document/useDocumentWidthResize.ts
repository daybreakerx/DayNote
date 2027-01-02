import type { ObsidianMarkdownEditorHandle } from "@daybreakerx/markdown-editor/react";
import {
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { settingsBridge } from "../../lib/bridge";
import {
  clampDocumentContentWidth,
  DEFAULT_DOCUMENT_CONTENT_WIDTH,
  MAX_DOCUMENT_CONTENT_WIDTH,
  MIN_DOCUMENT_CONTENT_WIDTH,
} from "../../types/settings";
import { DOC_HORIZONTAL_PADDING } from "./documentUtils";

export interface UseDocumentWidthResizeOptions {
  mainRef: RefObject<HTMLElement | null>;
  initialContentWidth?: number | null;
}

export interface ResizeHandleLayout {
  showResizeHandles: boolean;
  leftHandleCenter: number;
  rightHandleCenter: number;
}

export function computeResizeHandleLayout(
  mainWidth: number,
  contentWidth: number,
  hasSnapshot: boolean
): ResizeHandleLayout {
  const maxViewportContentWidth = Math.max(0, mainWidth - DOC_HORIZONTAL_PADDING);
  const showResizeHandles = hasSnapshot && maxViewportContentWidth >= MIN_DOCUMENT_CONTENT_WIDTH;
  const effectiveColumnWidth = showResizeHandles
    ? Math.min(contentWidth, maxViewportContentWidth)
    : maxViewportContentWidth;
  const leftHandleCenter = Math.max(10, (mainWidth - effectiveColumnWidth) / 2 - 12);
  const rightHandleCenter = Math.min(mainWidth - 16, (mainWidth + effectiveColumnWidth) / 2 + 12);
  return { showResizeHandles, leftHandleCenter, rightHandleCenter };
}

export function useDocumentWidthResize({
  mainRef,
  initialContentWidth,
}: UseDocumentWidthResizeOptions) {
  const [contentWidth, setContentWidth] = useState<number>(() =>
    initialContentWidth
      ? clampDocumentContentWidth(initialContentWidth)
      : DEFAULT_DOCUMENT_CONTENT_WIDTH
  );
  const [mainWidth, setMainWidth] = useState<number>(0);
  const [widthDragging, setWidthDragging] = useState<"left" | "right" | null>(null);
  const [widthBadge, setWidthBadge] = useState<string | null>(null);

  const mainWidthRef = useRef(mainWidth);
  mainWidthRef.current = mainWidth;
  const contentWidthRef = useRef(contentWidth);
  contentWidthRef.current = contentWidth;
  const widthDraggingRef = useRef(widthDragging);
  widthDraggingRef.current = widthDragging;
  const widthSaveTimerRef = useRef<number | null>(null);
  const widthBadgeTimerRef = useRef<number | null>(null);
  const widthDragCleanupRef = useRef<(() => void) | null>(null);

  const showWidthBadge = useCallback((width: number, autoHide = true) => {
    setWidthBadge(`${width}px`);
    if (widthBadgeTimerRef.current !== null) {
      window.clearTimeout(widthBadgeTimerRef.current);
      widthBadgeTimerRef.current = null;
    }
    if (autoHide) {
      widthBadgeTimerRef.current = window.setTimeout(() => {
        widthBadgeTimerRef.current = null;
        setWidthBadge(null);
      }, 950);
    }
  }, []);

  const persistContentWidth = useCallback((width: number) => {
    const clamped = clampDocumentContentWidth(width);
    if (widthSaveTimerRef.current !== null) {
      window.clearTimeout(widthSaveTimerRef.current);
    }
    widthSaveTimerRef.current = window.setTimeout(() => {
      widthSaveTimerRef.current = null;
      void settingsBridge.updateDocumentContentWidth(clamped).catch(() => {});
    }, 180);
  }, []);

  const syncContentWidthFromSettings = useCallback((width: number) => {
    if (widthDraggingRef.current === null && widthSaveTimerRef.current === null) {
      setContentWidth(clampDocumentContentWidth(width));
    }
  }, []);

  useEffect(() => {
    return () => {
      if (widthSaveTimerRef.current !== null) {
        window.clearTimeout(widthSaveTimerRef.current);
      }
      if (widthBadgeTimerRef.current !== null) {
        window.clearTimeout(widthBadgeTimerRef.current);
      }
      widthDragCleanupRef.current?.();
    };
  }, []);

  // Measure `<main>` width for symmetric content-column resize handles.
  useEffect(() => {
    const el = mainRef.current;
    if (!el) return;
    const measure = () => {
      const next = el.clientWidth;
      if (next > 0) setMainWidth(next);
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", measure);
      return () => window.removeEventListener("resize", measure);
    }
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (typeof width === "number" && Number.isFinite(width) && width > 0) {
        setMainWidth(width);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [mainRef]);

  const handleWidthResizePointerDown = useCallback(
    (side: "left" | "right", event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return;
      event.preventDefault();
      widthDragCleanupRef.current?.();

      const startX = event.clientX;
      const maxAtStart = Math.min(
        MAX_DOCUMENT_CONTENT_WIDTH,
        Math.max(
          MIN_DOCUMENT_CONTENT_WIDTH,
          Math.floor(mainWidthRef.current - DOC_HORIZONTAL_PADDING)
        )
      );
      const startWidth = Math.min(contentWidthRef.current, maxAtStart);
      let latestWidth = startWidth;
      setWidthDragging(side);
      showWidthBadge(startWidth, false);

      const onPointerMove = (moveEvent: PointerEvent) => {
        const outwardDelta =
          side === "right" ? moveEvent.clientX - startX : startX - moveEvent.clientX;
        const maxNow = Math.min(
          MAX_DOCUMENT_CONTENT_WIDTH,
          Math.max(
            MIN_DOCUMENT_CONTENT_WIDTH,
            Math.floor(mainWidthRef.current - DOC_HORIZONTAL_PADDING)
          )
        );
        const nextWidth = Math.round(
          Math.min(maxNow, Math.max(MIN_DOCUMENT_CONTENT_WIDTH, startWidth + 2 * outwardDelta))
        );
        latestWidth = nextWidth;
        setContentWidth(nextWidth);
        showWidthBadge(nextWidth, false);
      };

      const finish = () => {
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", finish);
        window.removeEventListener("pointercancel", finish);
        widthDragCleanupRef.current = null;
        setWidthDragging(null);
        showWidthBadge(latestWidth, true);
        persistContentWidth(latestWidth);
      };

      widthDragCleanupRef.current = finish;
      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", finish);
      window.addEventListener("pointercancel", finish);
    },
    [persistContentWidth, showWidthBadge]
  );

  const handleWidthResizeReset = useCallback(() => {
    setContentWidth(DEFAULT_DOCUMENT_CONTENT_WIDTH);
    showWidthBadge(DEFAULT_DOCUMENT_CONTENT_WIDTH, true);
    persistContentWidth(DEFAULT_DOCUMENT_CONTENT_WIDTH);
  }, [persistContentWidth, showWidthBadge]);

  return {
    contentWidth,
    mainWidth,
    widthDragging,
    widthBadge,
    syncContentWidthFromSettings,
    handleWidthResizePointerDown,
    handleWidthResizeReset,
  };
}

// Re-measure editor layout & preserve scroll anchor whenever font size or content width changes.
// useLayoutEffect arms the scroll guard synchronously before paint/clamp events fire.
export function usePreserveDocumentScroll(
  editorRef: RefObject<ObsidianMarkdownEditorHandle | null>,
  documentFontSize: number,
  contentWidth: number
): void {
  const layoutMeasureReadyRef = useRef(false);
  useLayoutEffect(() => {
    if (!layoutMeasureReadyRef.current) {
      layoutMeasureReadyRef.current = true;
      return;
    }
    editorRef.current?.requestMeasure({ preserveScroll: true });
  }, [editorRef, documentFontSize, contentWidth]);
}
