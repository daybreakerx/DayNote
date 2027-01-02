import {
  type Dispatch,
  type MutableRefObject,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { noteBridge } from "../../lib/bridge";
import type { TabSummary, WindowTabsPayload } from "../../types/note";
import {
  fireAndForget,
  TAB_DETACH_OUTSIDE_MARGIN_PX,
  TAB_DRAG_THRESHOLD_PX,
  type TabDragState,
} from "./noteUtils";

interface UseTabDragAndDetachParams {
  effectiveWindowLabel: string;
  editingTitle: boolean;
  windowRootRef: RefObject<HTMLDivElement | null>;
  headerRef: RefObject<HTMLElement | null>;
  tabsRef: MutableRefObject<TabSummary[]>;
  tabDragRef: MutableRefObject<TabDragState | null>;
  closeOverflow: (withCooldown?: boolean) => void;
  hideCollapsedOverflowPopup: (withCooldown?: boolean) => void;
  setMenuOpen: Dispatch<SetStateAction<boolean>>;
  flushContentSave: (flushCloudSync?: boolean) => Promise<boolean>;
  applyWindowTabsPayload: (payload: WindowTabsPayload) => void;
  handleSwitchTab: (targetNoteId: string) => Promise<void>;
  handleDetachTab: (targetNoteId: string, x?: number, y?: number) => Promise<void>;
}

export function useTabDragAndDetach({
  effectiveWindowLabel,
  editingTitle,
  windowRootRef,
  headerRef,
  tabsRef,
  tabDragRef,
  closeOverflow,
  hideCollapsedOverflowPopup,
  setMenuOpen,
  flushContentSave,
  applyWindowTabsPayload,
  handleSwitchTab,
  handleDetachTab,
}: UseTabDragAndDetachParams) {
  const [tabDrag, setTabDrag] = useState<TabDragState | null>(null);
  tabDragRef.current = tabDrag;
  const tabDragCleanupRef = useRef<(() => void) | null>(null);

  useEffect(() => {
    return () => {
      tabDragCleanupRef.current?.();
      tabDragCleanupRef.current = null;
    };
  }, []);

  // Drag-to-reorder between top tabs & drag-out-to-detach for both top tabs and overflow dropdown items
  const handleTabPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLElement>, tabId: string) => {
      if (event.button !== 0 || editingTitle) return;
      if ((event.target as HTMLElement).closest("[data-tab-close], button, input")) {
        return;
      }
      event.stopPropagation();

      tabDragCleanupRef.current?.();

      const pointerId = event.pointerId;
      const startX = event.clientX;
      const startY = event.clientY;
      let started = false;
      let detachReady = false;
      let dropTargetId: string | null = null;
      let dropSide: "before" | "after" | null = null;
      let capturedOnRoot = false;

      const releaseCapture = () => {
        if (!capturedOnRoot) return;
        capturedOnRoot = false;
        try {
          windowRootRef.current?.releasePointerCapture(pointerId);
        } catch {
          // ignore if capture was already released
        }
      };

      const cleanup = () => {
        releaseCapture();
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", onPointerUp);
        window.removeEventListener("pointercancel", onPointerCancel);
        window.removeEventListener("blur", onPointerCancel);
        if (tabDragCleanupRef.current === cleanup) {
          tabDragCleanupRef.current = null;
        }
      };

      const computeTopTabDrop = (
        clientX: number,
        clientY: number
      ): { targetId: string | null; side: "before" | "after" | null } => {
        if (clientY < -8 || clientY > 56) {
          return { targetId: null, side: null };
        }
        const headerEl = headerRef.current;
        if (!headerEl) return { targetId: null, side: null };
        const tabNodes = Array.from(headerEl.querySelectorAll<HTMLElement>("[data-top-tab-id]"));
        for (const node of tabNodes) {
          const rect = node.getBoundingClientRect();
          if (clientX >= rect.left - 4 && clientX <= rect.right + 4) {
            const candidateId = node.dataset.topTabId ?? null;
            if (!candidateId || candidateId === tabId) {
              return { targetId: null, side: null };
            }
            const side = clientX < rect.left + rect.width / 2 ? "before" : "after";
            return { targetId: candidateId, side };
          }
        }
        return { targetId: null, side: null };
      };

      const onPointerMove = (moveEvent: PointerEvent) => {
        if (moveEvent.pointerId !== pointerId) return;
        if ((moveEvent.buttons & 1) === 0) {
          cleanup();
          setTabDrag(null);
          return;
        }
        const dist = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY);
        if (!started) {
          if (dist < TAB_DRAG_THRESHOLD_PX) return;
          started = true;
          closeOverflow(false);
          hideCollapsedOverflowPopup(false);
          setMenuOpen(false);
          try {
            windowRootRef.current?.setPointerCapture(pointerId);
            capturedOnRoot = true;
          } catch {
            // Pointer capture may fail in synthetic test environments; window listeners remain active.
          }
        }

        const isOutside =
          moveEvent.clientX < -TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientX > window.innerWidth + TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientY < -TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientY > window.innerHeight + TAB_DETACH_OUTSIDE_MARGIN_PX;

        if (isOutside) {
          detachReady = true;
          dropTargetId = null;
          dropSide = null;
        } else {
          detachReady = false;
          const drop = computeTopTabDrop(moveEvent.clientX, moveEvent.clientY);
          dropTargetId = drop.targetId;
          dropSide = drop.side;
        }

        setTabDrag({
          draggedId: tabId,
          started: true,
          detachReady,
          dropTargetId,
          dropSide,
        });
      };

      const onPointerUp = (upEvent: PointerEvent) => {
        if (upEvent.pointerId !== pointerId) return;
        cleanup();
        setTabDrag(null);

        if (!started) {
          void handleSwitchTab(tabId);
          return;
        }

        if (detachReady && tabsRef.current.length >= 2) {
          const dropX = Math.round(upEvent.screenX - 80);
          const dropY = Math.max(0, Math.round(upEvent.screenY - 18));
          void handleDetachTab(tabId, dropX, dropY);
          return;
        }

        if (dropTargetId && dropSide) {
          const currentIds = tabsRef.current.map((t) => t.id);
          const withoutDragged = currentIds.filter((id) => id !== tabId);
          const targetIdx = withoutDragged.indexOf(dropTargetId);
          if (targetIdx >= 0) {
            const insertAt = dropSide === "before" ? targetIdx : targetIdx + 1;
            withoutDragged.splice(insertAt, 0, tabId);
            const changed = withoutDragged.some((id, idx) => id !== currentIds[idx]);
            if (changed) {
              void flushContentSave();
              fireAndForget(
                noteBridge
                  .reorderWindowTabs(effectiveWindowLabel, withoutDragged)
                  .then(applyWindowTabsPayload)
              );
            }
          }
        }
      };

      const onPointerCancel = () => {
        cleanup();
        setTabDrag(null);
      };

      tabDragCleanupRef.current = cleanup;
      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", onPointerUp);
      window.addEventListener("pointercancel", onPointerCancel);
      window.addEventListener("blur", onPointerCancel);
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      editingTitle,
      effectiveWindowLabel,
      flushContentSave,
      handleDetachTab,
      handleSwitchTab,
      headerRef,
      hideCollapsedOverflowPopup,
      setMenuOpen,
      tabsRef,
      windowRootRef,
    ]
  );

  return {
    tabDrag,
    handleTabPointerDown,
  };
}
