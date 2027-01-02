import {
  type Dispatch,
  type MutableRefObject,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { isTauriRuntime, notePopupBridge } from "../../lib/bridge";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import {
  buildSafeTriangle,
  createHoverIntentController,
  evaluateSafeTriangleMove,
  HOVER_INTENT_CONSTANTS,
  type OverflowOpenMode,
  resolveOverflowClickAction,
} from "../../lib/hoverIntent";
import {
  computeCollapsedOverflowLayout,
  computeOverflowBridge,
  computeOverflowPopoverLeft,
  OVERFLOW_POPOVER_WIDTH_PX,
  type OverflowTabItem,
  type TopTabLayoutResult,
} from "../../lib/tabLayout";
import type { DockVisualState, NoteColor } from "../../types/note";
import { formatShortcutLabel } from "../../types/settings";
import { fireAndForget, type TabDragState } from "./noteUtils";

export interface OverflowPopoverPosition {
  left: number;
  maxWidth?: number;
  bridgeLeft: number;
  bridgeWidth: number;
}

interface UseNoteOverflowParams {
  noteColor: NoteColor;
  overflowTabs: OverflowTabItem[];
  topTabLayout: TopTabLayoutResult;
  headerContentWidth: number;
  collapsed: boolean;
  collapsedRef: MutableRefObject<boolean>;
  dockVisualState: DockVisualState;
  dockVisualStateRef: MutableRefObject<DockVisualState>;
  titleEditingRef: MutableRefObject<boolean>;
  lastTypingAtRef: MutableRefObject<number>;
  headerRef: RefObject<HTMLElement | null>;
  actionsRef: RefObject<HTMLDivElement | null>;
  menuOpenRef: MutableRefObject<boolean>;
  setMenuOpen: Dispatch<SetStateAction<boolean>>;
  collapsedPopupKindRef: MutableRefObject<NotePopupKind | null>;
  updateCollapsedPopupKind: (next: NotePopupKind | null) => void;
  suppressPopupReopenKindRef: MutableRefObject<NotePopupKind | null>;
  tabDragRef: MutableRefObject<TabDragState | null>;
  clearSyncAlertBeforeOverflowRef: MutableRefObject<(closeExpanded: boolean) => void>;
}

export function useNoteOverflow({
  noteColor,
  overflowTabs,
  topTabLayout,
  headerContentWidth,
  collapsed,
  collapsedRef,
  dockVisualState,
  dockVisualStateRef,
  titleEditingRef,
  lastTypingAtRef,
  headerRef,
  actionsRef,
  menuOpenRef,
  setMenuOpen,
  collapsedPopupKindRef,
  updateCollapsedPopupKind,
  suppressPopupReopenKindRef,
  tabDragRef,
  clearSyncAlertBeforeOverflowRef,
}: UseNoteOverflowParams) {
  const [overflowMode, setOverflowMode] = useState<OverflowOpenMode>("closed");
  const overflowOpen = overflowMode !== "closed";
  const [overflowPos, setOverflowPos] = useState<OverflowPopoverPosition | null>(null);

  const overflowPopoverRef = useRef<HTMLDivElement | null>(null);
  const overflowButtonRef = useRef<HTMLButtonElement | null>(null);
  const overflowModeRef = useRef<OverflowOpenMode>("closed");
  overflowModeRef.current = overflowMode;
  const overflowOpenedAtRef = useRef(0);
  const overflowCooldownUntilRef = useRef(0);
  const overflowCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const collapsedOverflowModeRef = useRef<OverflowOpenMode>("closed");
  const collapsedOverflowOpenedAtRef = useRef(0);
  const collapsedOverflowHoveredRef = useRef(false);
  const collapsedOverflowCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const showCollapsedOverflowPopupRef = useRef<(focus: boolean) => void>(() => {});
  const overflowTriangleCleanupRef = useRef<(() => void) | null>(null);
  const hoverIntentRef = useRef<ReturnType<typeof createHoverIntentController> | null>(null);

  const clearOverflowCloseTimer = useCallback(() => {
    if (overflowCloseTimerRef.current) {
      clearTimeout(overflowCloseTimerRef.current);
      overflowCloseTimerRef.current = null;
    }
  }, []);

  const clearOverflowTriangle = useCallback(() => {
    overflowTriangleCleanupRef.current?.();
    overflowTriangleCleanupRef.current = null;
  }, []);

  const clearCloseTimers = useCallback(() => {
    clearOverflowCloseTimer();
    clearOverflowTriangle();
  }, [clearOverflowCloseTimer, clearOverflowTriangle]);

  const cancelHoverIntent = useCallback(() => {
    hoverIntentRef.current?.cancel();
  }, []);

  const openOverflow = useCallback(
    (mode: "hover" | "pinned") => {
      clearCloseTimers();
      hoverIntentRef.current?.cancel();
      overflowOpenedAtRef.current = Date.now();
      overflowModeRef.current = mode;
      setOverflowMode(mode);
    },
    [clearCloseTimers]
  );

  const closeOverflow = useCallback(
    (withCooldown = false) => {
      clearCloseTimers();
      hoverIntentRef.current?.cancel();
      if (withCooldown) {
        overflowCooldownUntilRef.current = Date.now() + HOVER_INTENT_CONSTANTS.COOLDOWN_MS;
      }
      overflowModeRef.current = "closed";
      setOverflowMode("closed");
    },
    [clearCloseTimers]
  );

  const scheduleOverflowClose = useCallback(
    (delayMs: number) => {
      clearOverflowCloseTimer();
      overflowCloseTimerRef.current = setTimeout(() => {
        overflowCloseTimerRef.current = null;
        if (overflowModeRef.current === "hover") closeOverflow(false);
      }, delayMs);
    },
    [clearOverflowCloseTimer, closeOverflow]
  );

  const clearCollapsedOverflowCloseTimer = useCallback(() => {
    if (collapsedOverflowCloseTimerRef.current) {
      clearTimeout(collapsedOverflowCloseTimerRef.current);
      collapsedOverflowCloseTimerRef.current = null;
    }
  }, []);

  const resetCollapsedOverflowState = useCallback(
    (alsoCancelHoverIntent = false) => {
      clearCollapsedOverflowCloseTimer();
      if (alsoCancelHoverIntent) {
        hoverIntentRef.current?.cancel();
      }
      collapsedOverflowModeRef.current = "closed";
      collapsedOverflowHoveredRef.current = false;
    },
    [clearCollapsedOverflowCloseTimer]
  );

  const setCollapsedOverflowHovered = useCallback((hovered: boolean) => {
    collapsedOverflowHoveredRef.current = hovered;
  }, []);

  const hideCollapsedOverflowPopup = useCallback(
    (withCooldown = false) => {
      clearCollapsedOverflowCloseTimer();
      hoverIntentRef.current?.cancel();
      if (withCooldown) {
        overflowCooldownUntilRef.current = Date.now() + HOVER_INTENT_CONSTANTS.COOLDOWN_MS;
      }
      collapsedOverflowModeRef.current = "closed";
      collapsedOverflowHoveredRef.current = false;
      if (collapsedPopupKindRef.current === "overflow-tabs") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    },
    [clearCollapsedOverflowCloseTimer, collapsedPopupKindRef, updateCollapsedPopupKind]
  );

  const scheduleCollapsedOverflowClose = useCallback(
    (delayMs = 200) => {
      clearCollapsedOverflowCloseTimer();
      collapsedOverflowCloseTimerRef.current = setTimeout(() => {
        collapsedOverflowCloseTimerRef.current = null;
        if (collapsedOverflowModeRef.current === "hover" && !collapsedOverflowHoveredRef.current) {
          hideCollapsedOverflowPopup(false);
        }
      }, delayMs);
    },
    [clearCollapsedOverflowCloseTimer, hideCollapsedOverflowPopup]
  );

  const showCollapsedOverflowPopup = useCallback(
    (focus: boolean) => {
      const btnEl = overflowButtonRef.current;
      if (!btnEl || overflowTabs.length === 0) return;
      clearCollapsedOverflowCloseTimer();
      clearSyncAlertBeforeOverflowRef.current(false);
      const rect = btnEl.getBoundingClientRect();
      const estHeight = Math.min(296, 86 + overflowTabs.length * 30);
      collapsedOverflowModeRef.current = focus ? "pinned" : "hover";
      collapsedOverflowOpenedAtRef.current = Date.now();
      updateCollapsedPopupKind("overflow-tabs");
      fireAndForget(
        notePopupBridge.show({
          kind: "overflow-tabs",
          anchorX: rect.left,
          anchorY: rect.top,
          anchorWidth: rect.width,
          anchorHeight: rect.height,
          align: "start",
          width: 216,
          height: estHeight,
          focus,
          payload: {
            color: noteColor,
            tabs: overflowTabs.map(({ tab, slotNumber }) => ({
              tab,
              slotNumber,
            })),
            newNoteTabShortcut: formatShortcutLabel("CmdOrCtrl+T") || "Ctrl+T",
          },
        })
      );
    },
    [
      clearCollapsedOverflowCloseTimer,
      clearSyncAlertBeforeOverflowRef,
      noteColor,
      overflowTabs,
      updateCollapsedPopupKind,
    ]
  );
  showCollapsedOverflowPopupRef.current = showCollapsedOverflowPopup;

  const isOverflowHoverMuted = useCallback(
    (buttons: number) => {
      if (dockVisualStateRef.current === "hidden") return true;
      if (
        titleEditingRef.current ||
        menuOpenRef.current ||
        collapsedPopupKindRef.current === "more-menu" ||
        tabDragRef.current?.started
      ) {
        return true;
      }
      if (buttons !== 0) return true;
      const now = Date.now();
      if (now - lastTypingAtRef.current < HOVER_INTENT_CONSTANTS.TYPING_QUIET_MS) {
        return true;
      }
      if (now < overflowCooldownUntilRef.current) return true;
      return false;
    },
    [
      collapsedPopupKindRef,
      dockVisualStateRef,
      lastTypingAtRef,
      menuOpenRef,
      tabDragRef,
      titleEditingRef,
    ]
  );

  const getHoverIntent = useCallback(() => {
    if (!hoverIntentRef.current) {
      hoverIntentRef.current = createHoverIntentController({
        onTrigger: () => {
          if (isOverflowHoverMuted(0)) return;
          if (collapsedRef.current && isTauriRuntime()) {
            if (collapsedOverflowModeRef.current !== "closed") return;
            showCollapsedOverflowPopupRef.current(false);
            return;
          }
          if (overflowModeRef.current !== "closed") return;
          openOverflow("hover");
        },
      });
    }
    return hoverIntentRef.current;
  }, [collapsedRef, isOverflowHoverMuted, openOverflow]);

  const handleOverflowPointerEnter = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      if (collapsedRef.current && isTauriRuntime()) {
        clearCollapsedOverflowCloseTimer();
        if (collapsedOverflowModeRef.current !== "closed") return;
        if (isOverflowHoverMuted(event.buttons)) return;
        getHoverIntent().enter(event.clientX, event.clientY);
        return;
      }
      // Always cancel any pending close/triangle first (e.g. cursor bouncing back from popover).
      clearCloseTimers();
      if (overflowModeRef.current !== "closed") return;
      if (isOverflowHoverMuted(event.buttons)) return;
      getHoverIntent().enter(event.clientX, event.clientY);
    },
    [
      clearCloseTimers,
      clearCollapsedOverflowCloseTimer,
      collapsedRef,
      getHoverIntent,
      isOverflowHoverMuted,
    ]
  );

  const handleOverflowPointerMove = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      if (collapsedRef.current && isTauriRuntime()) {
        if (collapsedOverflowModeRef.current !== "closed") return;
        hoverIntentRef.current?.move(event.clientX, event.clientY);
        return;
      }
      if (overflowModeRef.current !== "closed") return;
      hoverIntentRef.current?.move(event.clientX, event.clientY);
    },
    [collapsedRef]
  );

  const handleOverflowPointerLeave = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      hoverIntentRef.current?.leave();
      if (collapsedRef.current && isTauriRuntime()) {
        if (collapsedOverflowModeRef.current === "hover" && !collapsedOverflowHoveredRef.current) {
          scheduleCollapsedOverflowClose(200);
        }
        return;
      }
      if (overflowModeRef.current !== "hover") return;
      const popoverEl = overflowPopoverRef.current;
      if (!popoverEl) {
        scheduleOverflowClose(HOVER_INTENT_CONSTANTS.LEAVE_FALLBACK_MS);
        return;
      }
      const related = event.relatedTarget as Node | null;
      if (related && popoverEl.contains(related)) return;

      clearOverflowCloseTimer();
      clearOverflowTriangle();

      const rect = popoverEl.getBoundingClientRect();
      const triangle = buildSafeTriangle({ x: event.clientX, y: event.clientY }, rect);
      const leaveAt = Date.now();
      let maxReachedY = event.clientY;

      const finishCleanup = () => {
        window.removeEventListener("pointermove", onWindowMove);
        document.documentElement.removeEventListener("pointerleave", onDocLeave);
        if (overflowTriangleCleanupRef.current === finishCleanup) {
          overflowTriangleCleanupRef.current = null;
        }
      };

      const onWindowMove = (moveEvent: PointerEvent) => {
        if (overflowModeRef.current !== "hover") {
          finishCleanup();
          return;
        }
        const popover = overflowPopoverRef.current;
        const button = overflowButtonRef.current;
        const target = moveEvent.target instanceof Node ? moveEvent.target : null;
        if (
          (popover && target && popover.contains(target)) ||
          (button && target && button.contains(target))
        ) {
          clearOverflowCloseTimer();
          finishCleanup();
          return;
        }
        const result = evaluateSafeTriangleMove(
          { x: moveEvent.clientX, y: moveEvent.clientY },
          triangle,
          { maxReachedY, leaveAt },
          Date.now()
        );
        if (result.zone === "advancing") {
          maxReachedY = result.nextMaxReachedY;
          scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_HOLD_MS);
        } else if (result.zone === "holding") {
          // Stay inside the triangle without resetting the close timer so high-frequency
          // diagonal pointer moves are not falsely rejected while jitter cannot stall closing.
        } else {
          finishCleanup();
          scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_LEAVE_GRACE_MS);
        }
      };

      const onDocLeave = () => {
        finishCleanup();
        scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_LEAVE_GRACE_MS);
      };

      overflowTriangleCleanupRef.current = finishCleanup;
      window.addEventListener("pointermove", onWindowMove);
      document.documentElement.addEventListener("pointerleave", onDocLeave);
      scheduleOverflowClose(HOVER_INTENT_CONSTANTS.LEAVE_FALLBACK_MS);
    },
    [
      clearOverflowCloseTimer,
      clearOverflowTriangle,
      collapsedRef,
      scheduleCollapsedOverflowClose,
      scheduleOverflowClose,
    ]
  );

  const handleOverflowPopoverEnter = useCallback(() => {
    clearCloseTimers();
  }, [clearCloseTimers]);

  const handleOverflowPopoverLeave = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (overflowModeRef.current !== "hover") return;
      const related = event.relatedTarget as Node | null;
      if (related && overflowButtonRef.current?.contains(related)) return;
      scheduleOverflowClose(HOVER_INTENT_CONSTANTS.POPOVER_LEAVE_MS);
    },
    [scheduleOverflowClose]
  );

  const handleOverflowButtonPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      event.stopPropagation();
      suppressPopupReopenKindRef.current =
        collapsedRef.current &&
        isTauriRuntime() &&
        collapsedPopupKindRef.current === "overflow-tabs" &&
        collapsedOverflowModeRef.current === "pinned"
          ? "overflow-tabs"
          : null;
    },
    [collapsedPopupKindRef, collapsedRef, suppressPopupReopenKindRef]
  );

  const handleOverflowButtonClick = useCallback(() => {
    const suppressed = suppressPopupReopenKindRef.current;
    suppressPopupReopenKindRef.current = null;
    setMenuOpen(false);
    clearSyncAlertBeforeOverflowRef.current(true);
    hoverIntentRef.current?.cancel();
    if (collapsedRef.current && isTauriRuntime()) {
      if (suppressed === "overflow-tabs") {
        hideCollapsedOverflowPopup(true);
        return;
      }
      const action = resolveOverflowClickAction(
        collapsedOverflowModeRef.current,
        collapsedOverflowOpenedAtRef.current,
        Date.now()
      );
      if (action === "close") {
        hideCollapsedOverflowPopup(true);
      } else {
        showCollapsedOverflowPopup(true);
      }
      return;
    }
    const action = resolveOverflowClickAction(
      overflowModeRef.current,
      overflowOpenedAtRef.current,
      Date.now()
    );
    if (action === "close") {
      closeOverflow(true);
    } else {
      openOverflow("pinned");
    }
  }, [
    clearSyncAlertBeforeOverflowRef,
    closeOverflow,
    collapsedRef,
    hideCollapsedOverflowPopup,
    openOverflow,
    setMenuOpen,
    showCollapsedOverflowPopup,
    suppressPopupReopenKindRef,
  ]);

  // Never leave the overflow state "open" when there is nothing to overflow or the docked window hides.
  useEffect(() => {
    if (overflowTabs.length === 0 || dockVisualState === "hidden") {
      if (overflowModeRef.current !== "closed") {
        closeOverflow(false);
      }
      if (
        collapsedOverflowModeRef.current !== "closed" ||
        collapsedPopupKindRef.current === "overflow-tabs"
      ) {
        hideCollapsedOverflowPopup(false);
      }
    }
  }, [
    overflowTabs.length,
    dockVisualState,
    closeOverflow,
    collapsedPopupKindRef,
    hideCollapsedOverflowPopup,
  ]);

  // Position the overflow popover relative to the `+N` button, keeping it in sync on resize/tab changes.
  useLayoutEffect(() => {
    if (!overflowOpen || overflowTabs.length === 0) {
      setOverflowPos(null);
      return;
    }
    const update = () => {
      const headerEl = headerRef.current;
      const btnEl = overflowButtonRef.current;
      if (!headerEl || !btnEl) return;
      const headerRect = headerEl.getBoundingClientRect();
      const btnRect = btnEl.getBoundingClientRect();
      if (headerRect.width <= 0 || btnRect.width <= 0) return;
      const anchorLeft = btnRect.left - headerRect.left;
      if (collapsedRef.current) {
        const actionsEl = actionsRef.current;
        const actionsWidth = actionsEl
          ? Math.max(0, headerRect.right - actionsEl.getBoundingClientRect().left)
          : 54;
        const layout = computeCollapsedOverflowLayout(
          anchorLeft,
          btnRect.width,
          headerRect.width,
          actionsWidth
        );
        setOverflowPos({
          left: layout.left,
          maxWidth: layout.maxWidth,
          bridgeLeft: 0,
          bridgeWidth: 0,
        });
      } else {
        const popoverWidth = Math.min(
          OVERFLOW_POPOVER_WIDTH_PX,
          Math.max(120, headerRect.width - 16)
        );
        const left = computeOverflowPopoverLeft(anchorLeft, headerRect.width, popoverWidth);
        const bridge = computeOverflowBridge(anchorLeft, btnRect.width, left, popoverWidth);
        setOverflowPos({
          left,
          bridgeLeft: bridge.bridgeLeft,
          bridgeWidth: bridge.bridgeWidth,
        });
      }
    };
    update();
    if (typeof window === "undefined") return;
    const raf = window.requestAnimationFrame(update);
    return () => window.cancelAnimationFrame(raf);
  }, [
    actionsRef,
    collapsed,
    collapsedRef,
    headerContentWidth,
    headerRef,
    overflowOpen,
    overflowTabs.length,
    topTabLayout,
  ]);

  // Close hover-opened overflow and cancel hover intent when losing focus.
  useEffect(() => {
    const onBlur = () => {
      hoverIntentRef.current?.cancel();
      if (overflowModeRef.current === "hover") {
        closeOverflow(false);
      }
      if (collapsedOverflowModeRef.current === "hover" && !collapsedOverflowHoveredRef.current) {
        hideCollapsedOverflowPopup(false);
      }
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [closeOverflow, hideCollapsedOverflowPopup]);

  // Cleanup overflow timers, safe-triangle listeners, and hover sampler on unmount.
  useEffect(() => {
    return () => {
      clearOverflowCloseTimer();
      clearOverflowTriangle();
      clearCollapsedOverflowCloseTimer();
      hoverIntentRef.current?.cancel();
      hoverIntentRef.current = null;
    };
  }, [clearCollapsedOverflowCloseTimer, clearOverflowCloseTimer, clearOverflowTriangle]);

  return {
    overflowMode,
    overflowOpen,
    overflowPos,
    overflowPopoverRef,
    overflowButtonRef,
    closeOverflow,
    hideCollapsedOverflowPopup,
    clearCollapsedOverflowCloseTimer,
    resetCollapsedOverflowState,
    setCollapsedOverflowHovered,
    scheduleCollapsedOverflowClose,
    cancelHoverIntent,
    handleOverflowPointerEnter,
    handleOverflowPointerMove,
    handleOverflowPointerLeave,
    handleOverflowPopoverEnter,
    handleOverflowPopoverLeave,
    handleOverflowButtonPointerDown,
    handleOverflowButtonClick,
  };
}
