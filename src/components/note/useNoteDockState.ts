import {
  type Dispatch,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { noteBridge } from "../../lib/bridge";
import type {
  DockEdge,
  DockHideMode,
  DockStatePayload,
  DockVisualState,
  MergePreviewPayload,
  Note,
} from "../../types/note";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
} from "../../types/settings";
import { type DockHandleMetrics, fireAndForget } from "./noteUtils";

interface UseNoteDockStateParams {
  effectiveWindowLabel: string;
  initialDockEdge: DockEdge | null;
  initialDockState?: DockStatePayload;
  initialDockHideMode?: DockHideMode;
  initialDockPeekWidth?: number;
  initialDockHandleLength?: number;
  setNote: Dispatch<SetStateAction<Note>>;
}

export function useNoteDockState({
  effectiveWindowLabel,
  initialDockEdge,
  initialDockState,
  initialDockHideMode,
  initialDockPeekWidth,
  initialDockHandleLength,
  setNote,
}: UseNoteDockStateParams) {
  const [dockEdge, setDockEdge] = useState<DockEdge | null>(initialDockEdge);
  const [dockVisualState, setDockVisualState] = useState<DockVisualState>(
    initialDockState?.visualState ?? (initialDockEdge ? "expanded" : "normal")
  );
  const [autoHidePaused, setAutoHidePaused] = useState(initialDockState?.autoHidePaused ?? false);
  const [dockHideMode, setDockHideMode] = useState<DockHideMode>(
    initialDockState?.dockHideMode ?? initialDockHideMode ?? DEFAULT_DOCK_HIDE_MODE
  );
  const [dockPeekWidth, setDockPeekWidth] = useState<number>(
    initialDockPeekWidth ?? DEFAULT_DOCK_PEEK_WIDTH
  );
  const [dockHandleLength, setDockHandleLength] = useState<number>(
    initialDockHandleLength ?? DEFAULT_DOCK_HANDLE_LENGTH
  );
  const [dockHandleMetrics, setDockHandleMetrics] = useState<DockHandleMetrics | null>(() => {
    if (initialDockState?.visualState !== "hidden") return null;
    return {
      offset: initialDockState.handleOffset,
      length:
        initialDockState.handleLength ?? initialDockHandleLength ?? DEFAULT_DOCK_HANDLE_LENGTH,
      thickness:
        initialDockState.handleThickness ?? initialDockPeekWidth ?? DEFAULT_DOCK_PEEK_WIDTH,
    };
  });
  const [mergePreview, setMergePreview] = useState<MergePreviewPayload | null>(null);

  const dockEdgeRef = useRef(dockEdge);
  dockEdgeRef.current = dockEdge;
  const dockVisualStateRef = useRef(dockVisualState);
  dockVisualStateRef.current = dockVisualState;
  const dockPeekWidthRef = useRef(dockPeekWidth);
  dockPeekWidthRef.current = dockPeekWidth;
  const dockHandleLengthRef = useRef(dockHandleLength);
  dockHandleLengthRef.current = dockHandleLength;
  const lastActivitySentRef = useRef(0);
  const hasInitialDockStateRef = useRef(Boolean(initialDockState));

  // Subscribe to drag-to-merge hover preview events from Rust DockManager.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeMergePreview((payload) => {
          if (!active) return;
          setMergePreview(payload.active ? payload : null);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, []);

  // Sync dock state from Rust DockManager (single source of truth)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    const applyDockState = (state: DockStatePayload) => {
      if (!mounted || !state) return;
      setDockEdge(state.dockEdge);
      setDockVisualState(state.visualState);
      setAutoHidePaused(state.autoHidePaused);
      if (state.dockHideMode !== undefined) {
        setDockHideMode(state.dockHideMode);
      }
      if (state.visualState === "hidden") {
        setDockHandleMetrics((prev) => ({
          offset: state.handleOffset ?? prev?.offset,
          length: state.handleLength ?? prev?.length ?? dockHandleLengthRef.current,
          thickness: state.handleThickness ?? prev?.thickness ?? dockPeekWidthRef.current,
        }));
      } else {
        setDockHandleMetrics(null);
      }
      setNote((prev) =>
        prev.meta.dockEdge === state.dockEdge
          ? prev
          : { ...prev, meta: { ...prev.meta, dockEdge: state.dockEdge } }
      );
    };

    if (!hasInitialDockStateRef.current) {
      fireAndForget(
        Promise.resolve(noteBridge.getDockState(effectiveWindowLabel)).then(applyDockState)
      );
    } else {
      hasInitialDockStateRef.current = false;
    }

    fireAndForget(
      Promise.resolve(noteBridge.subscribeDockState(effectiveWindowLabel, applyDockState)).then(
        (fn) => {
          if (typeof fn !== "function") return;
          if (mounted) {
            unsub = fn;
          } else {
            fn();
          }
        }
      )
    );

    return () => {
      mounted = false;
      unsub?.();
    };
  }, [effectiveWindowLabel, setNote]);

  // Throttle typing heartbeat to DockManager so active typing never auto-hides the window
  const notifyTypingActivity = useCallback(() => {
    const now = Date.now();
    if (now - lastActivitySentRef.current > 500) {
      lastActivitySentRef.current = now;
      void noteBridge.notifyNoteActivity(effectiveWindowLabel, true);
    }
  }, [effectiveWindowLabel]);

  const handleSelectionHoldChange = useCallback(
    (holding: boolean) => {
      fireAndForget(noteBridge.notifyNoteActivity(effectiveWindowLabel, false, undefined, holding));
    },
    [effectiveWindowLabel]
  );

  const handleToggleDock = useCallback(async () => {
    const updated = await noteBridge.toggleNoteDock(effectiveWindowLabel);
    setNote((prev) => (prev.meta.id === updated.meta.id ? { ...prev, meta: updated.meta } : prev));
    const nextEdge = updated.meta.dockEdge ?? null;
    setDockEdge(nextEdge);
    setDockVisualState(nextEdge ? "expanded" : "normal");
    if (!nextEdge) {
      setAutoHidePaused(false);
    }
  }, [effectiveWindowLabel, setNote]);

  const handleToggleAutoHidePause = useCallback(async () => {
    const next = await noteBridge.toggleDockAutoHidePause(effectiveWindowLabel);
    setAutoHidePaused(next.autoHidePaused);
    setDockEdge(next.dockEdge);
    setDockVisualState(next.visualState);
    setNote((prev) =>
      prev.meta.dockEdge === next.dockEdge
        ? prev
        : { ...prev, meta: { ...prev.meta, dockEdge: next.dockEdge } }
    );
  }, [effectiveWindowLabel, setNote]);

  const hideDockedNote = useCallback(() => {
    fireAndForget(noteBridge.hideDockedNote(effectiveWindowLabel));
  }, [effectiveWindowLabel]);

  const syncDockEdgeFromPayload = useCallback((edge: DockEdge | null) => {
    setDockEdge(edge);
    if (!edge) {
      setDockVisualState("normal");
      setAutoHidePaused(false);
      setDockHandleMetrics(null);
    }
  }, []);

  return {
    dockEdge,
    dockEdgeRef,
    dockVisualState,
    dockVisualStateRef,
    autoHidePaused,
    dockHideMode,
    setDockHideMode,
    dockPeekWidth,
    setDockPeekWidth,
    dockHandleLength,
    setDockHandleLength,
    dockHandleMetrics,
    mergePreview,
    notifyTypingActivity,
    handleSelectionHoldChange,
    handleToggleDock,
    handleToggleAutoHidePause,
    hideDockedNote,
    syncDockEdgeFromPayload,
  };
}

// Hold docked window open while popover menu, overflow dropdown, sync alert, or title editing is active
export function useDockHoldOpen(effectiveWindowLabel: string, holdOpen: boolean) {
  useEffect(() => {
    fireAndForget(noteBridge.notifyNoteActivity(effectiveWindowLabel, false, holdOpen));
  }, [effectiveWindowLabel, holdOpen]);
}
