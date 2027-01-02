import {
  type Dispatch,
  type MouseEvent as ReactMouseEvent,
  type MutableRefObject,
  type PointerEvent as ReactPointerEvent,
  type SetStateAction,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { isTauriRuntime, notePopupBridge, settingsBridge, syncBridge } from "../../lib/bridge";
import type { NotePopupKind } from "../../lib/bridge/notePopupBridge";
import { useI18n } from "../../lib/i18n";
import {
  evaluateStickySyncAlert,
  formatNormalSyncTooltip,
  shouldShowWelcomeCloudGuide,
} from "../../lib/syncAlert";
import type { NoteColor } from "../../types/note";
import type { SyncSnapshot } from "../../types/sync";
import { fireAndForget } from "./noteUtils";

interface UseNoteStatusPopupsParams {
  noteColor: NoteColor;
  collapsedRef: MutableRefObject<boolean>;
  syncSnapshot: SyncSnapshot | null;
  setSyncSnapshot: Dispatch<SetStateAction<SyncSnapshot | null>>;
  welcomeCloudGuideDismissed: boolean;
  setWelcomeCloudGuideDismissed: Dispatch<SetStateAction<boolean>>;
  collapsedPopupKindRef: MutableRefObject<NotePopupKind | null>;
  updateCollapsedPopupKind: (next: NotePopupKind | null) => void;
  suppressPopupReopenKindRef: MutableRefObject<NotePopupKind | null>;
  clearSyncAlertBeforeOverflowRef: MutableRefObject<(closeExpanded: boolean) => void>;
  resetCollapsedOverflowState: (alsoCancelHoverIntent?: boolean) => void;
}

export function useNoteStatusPopups({
  noteColor,
  collapsedRef,
  syncSnapshot,
  setSyncSnapshot,
  welcomeCloudGuideDismissed,
  setWelcomeCloudGuideDismissed,
  collapsedPopupKindRef,
  updateCollapsedPopupKind,
  suppressPopupReopenKindRef,
  clearSyncAlertBeforeOverflowRef,
  resetCollapsedOverflowState,
}: UseNoteStatusPopupsParams) {
  const { t } = useI18n();
  const [syncAlertOpen, setSyncAlertOpen] = useState(false);
  const [syncAlertPopoverLeft, setSyncAlertPopoverLeft] = useState(8);
  const [welcomeGuideOpen, setWelcomeGuideOpen] = useState(false);
  const [welcomeGuidePopoverLeft, setWelcomeGuidePopoverLeft] = useState(8);

  const syncAlertDotRef = useRef<HTMLButtonElement | null>(null);
  const syncAlertPopoverRef = useRef<HTMLDivElement | null>(null);
  const syncAlertOpenTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const syncAlertCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const syncAlertPopupHoveredRef = useRef(false);
  const welcomeGuideDotRef = useRef<HTMLButtonElement | null>(null);
  const welcomeGuidePopoverRef = useRef<HTMLDivElement | null>(null);
  const welcomeGuideOpenTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const welcomeGuideCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const welcomeGuidePopupHoveredRef = useRef(false);

  const syncAlert = useMemo(() => evaluateStickySyncAlert(syncSnapshot, t), [syncSnapshot, t]);
  const showWelcomeGuide = useMemo(
    () => !syncAlert && shouldShowWelcomeCloudGuide(syncSnapshot, welcomeCloudGuideDismissed),
    [syncAlert, syncSnapshot, welcomeCloudGuideDismissed]
  );
  const normalSyncTooltip = useMemo(
    () => (syncAlert ? null : formatNormalSyncTooltip(syncSnapshot, t)),
    [syncAlert, syncSnapshot, t]
  );

  const clearSyncAlertTimers = useCallback(() => {
    if (syncAlertOpenTimerRef.current) {
      clearTimeout(syncAlertOpenTimerRef.current);
      syncAlertOpenTimerRef.current = null;
    }
    if (syncAlertCloseTimerRef.current) {
      clearTimeout(syncAlertCloseTimerRef.current);
      syncAlertCloseTimerRef.current = null;
    }
  }, []);

  const clearWelcomeGuideTimers = useCallback(() => {
    if (welcomeGuideOpenTimerRef.current) {
      clearTimeout(welcomeGuideOpenTimerRef.current);
      welcomeGuideOpenTimerRef.current = null;
    }
    if (welcomeGuideCloseTimerRef.current) {
      clearTimeout(welcomeGuideCloseTimerRef.current);
      welcomeGuideCloseTimerRef.current = null;
    }
  }, []);

  clearSyncAlertBeforeOverflowRef.current = (closeExpanded: boolean) => {
    if (closeExpanded) {
      setSyncAlertOpen(false);
      return;
    }
    clearSyncAlertTimers();
    syncAlertPopupHoveredRef.current = false;
  };

  useEffect(() => {
    return () => {
      clearSyncAlertTimers();
      clearWelcomeGuideTimers();
    };
  }, [clearSyncAlertTimers, clearWelcomeGuideTimers]);

  useEffect(() => {
    if (!syncAlert) {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    }
  }, [clearSyncAlertTimers, collapsedPopupKindRef, syncAlert, updateCollapsedPopupKind]);

  useEffect(() => {
    if (!showWelcomeGuide) {
      clearWelcomeGuideTimers();
      setWelcomeGuideOpen(false);
      if (collapsedPopupKindRef.current === "welcome-guide") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    }
  }, [clearWelcomeGuideTimers, collapsedPopupKindRef, showWelcomeGuide, updateCollapsedPopupKind]);

  useEffect(() => {
    if (!welcomeGuideOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (
        (welcomeGuidePopoverRef.current &&
          target &&
          welcomeGuidePopoverRef.current.contains(target)) ||
        (welcomeGuideDotRef.current && target && welcomeGuideDotRef.current.contains(target))
      ) {
        return;
      }
      setWelcomeGuideOpen(false);
    };
    window.addEventListener("mousedown", onMouseDown);
    return () => window.removeEventListener("mousedown", onMouseDown);
  }, [welcomeGuideOpen]);

  useEffect(() => {
    if (!syncAlertOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (
        (syncAlertPopoverRef.current && target && syncAlertPopoverRef.current.contains(target)) ||
        (syncAlertDotRef.current && target && syncAlertDotRef.current.contains(target))
      ) {
        return;
      }
      setSyncAlertOpen(false);
    };
    window.addEventListener("mousedown", onMouseDown);
    return () => window.removeEventListener("mousedown", onMouseDown);
  }, [syncAlertOpen]);

  const handleSyncAlertPrimary = useCallback(
    (action: "open_account" | "retry_sync") => {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
      if (action === "open_account") {
        fireAndForget(syncBridge.openSettingsSection("account"));
      } else {
        fireAndForget(syncBridge.syncNow());
      }
    },
    [clearSyncAlertTimers, collapsedPopupKindRef, updateCollapsedPopupKind]
  );

  const handleSyncAlertDismiss = useCallback(
    (alertKey: string) => {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
      fireAndForget(
        syncBridge.dismissSyncAlert(alertKey).then((snap) => {
          setSyncSnapshot(snap);
        })
      );
    },
    [clearSyncAlertTimers, collapsedPopupKindRef, setSyncSnapshot, updateCollapsedPopupKind]
  );

  const openSyncAlert = useCallback(
    (focus: boolean) => {
      if (!syncAlert) return;
      clearSyncAlertTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        const dotEl = syncAlertDotRef.current;
        if (!dotEl) return;
        resetCollapsedOverflowState(true);
        const rect = dotEl.getBoundingClientRect();
        updateCollapsedPopupKind("sync-alert");
        fireAndForget(
          notePopupBridge.show({
            kind: "sync-alert",
            anchorX: rect.left,
            anchorY: rect.top,
            anchorWidth: rect.width,
            anchorHeight: rect.height,
            align: "start",
            width: 268,
            height: 118,
            focus,
            payload: {
              color: noteColor,
              alert: syncAlert,
            },
          })
        );
      } else {
        const dotEl = syncAlertDotRef.current;
        if (dotEl && typeof window !== "undefined") {
          const rect = dotEl.getBoundingClientRect();
          const maxLeft = Math.max(8, window.innerWidth - 272);
          setSyncAlertPopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
        }
        setSyncAlertOpen(true);
      }
    },
    [
      clearSyncAlertTimers,
      collapsedRef,
      noteColor,
      resetCollapsedOverflowState,
      syncAlert,
      updateCollapsedPopupKind,
    ]
  );

  const scheduleSyncAlertClose = useCallback(() => {
    clearSyncAlertTimers();
    syncAlertCloseTimerRef.current = setTimeout(() => {
      syncAlertCloseTimerRef.current = null;
      if (collapsedRef.current && isTauriRuntime()) {
        if (!syncAlertPopupHoveredRef.current && collapsedPopupKindRef.current === "sync-alert") {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        }
      } else {
        setSyncAlertOpen(false);
      }
    }, 220);
  }, [clearSyncAlertTimers, collapsedPopupKindRef, collapsedRef, updateCollapsedPopupKind]);

  const handleSyncAlertDotPointerDown = useCallback(
    (e: ReactPointerEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      suppressPopupReopenKindRef.current =
        collapsedRef.current && isTauriRuntime() && collapsedPopupKindRef.current === "sync-alert"
          ? "sync-alert"
          : null;
    },
    [collapsedPopupKindRef, collapsedRef, suppressPopupReopenKindRef]
  );

  const handleSyncAlertDotEnter = useCallback(() => {
    if (!syncAlert) return;
    clearSyncAlertTimers();
    syncAlertOpenTimerRef.current = setTimeout(() => {
      syncAlertOpenTimerRef.current = null;
      openSyncAlert(false);
    }, 140);
  }, [clearSyncAlertTimers, openSyncAlert, syncAlert]);

  const handleSyncAlertDotLeave = useCallback(() => {
    if (syncAlertOpenTimerRef.current) {
      clearTimeout(syncAlertOpenTimerRef.current);
      syncAlertOpenTimerRef.current = null;
    }
    scheduleSyncAlertClose();
  }, [scheduleSyncAlertClose]);

  const handleSyncAlertDotClick = useCallback(
    (e: ReactMouseEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      const suppressed = suppressPopupReopenKindRef.current;
      suppressPopupReopenKindRef.current = null;
      if (!syncAlert) return;
      clearSyncAlertTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        if (suppressed === "sync-alert" || collapsedPopupKindRef.current === "sync-alert") {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        } else {
          openSyncAlert(true);
        }
      } else {
        setSyncAlertOpen((v) => {
          if (!v && syncAlertDotRef.current && typeof window !== "undefined") {
            const rect = syncAlertDotRef.current.getBoundingClientRect();
            const maxLeft = Math.max(8, window.innerWidth - 272);
            setSyncAlertPopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
          }
          return !v;
        });
      }
    },
    [
      clearSyncAlertTimers,
      collapsedPopupKindRef,
      collapsedRef,
      openSyncAlert,
      suppressPopupReopenKindRef,
      syncAlert,
      updateCollapsedPopupKind,
    ]
  );

  const handleWelcomeGuideLogin = useCallback(() => {
    clearWelcomeGuideTimers();
    setWelcomeGuideOpen(false);
    if (collapsedPopupKindRef.current === "welcome-guide") {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    fireAndForget(syncBridge.openSettingsSection("account"));
  }, [clearWelcomeGuideTimers, collapsedPopupKindRef, updateCollapsedPopupKind]);

  const handleWelcomeGuideDismiss = useCallback(() => {
    clearWelcomeGuideTimers();
    setWelcomeGuideOpen(false);
    setWelcomeCloudGuideDismissed(true);
    if (collapsedPopupKindRef.current === "welcome-guide") {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    fireAndForget(
      settingsBridge.dismissWelcomeCloudGuide().then((snap) => {
        if (typeof snap?.welcomeCloudGuideDismissed === "boolean") {
          setWelcomeCloudGuideDismissed(snap.welcomeCloudGuideDismissed);
        }
      })
    );
  }, [
    clearWelcomeGuideTimers,
    collapsedPopupKindRef,
    setWelcomeCloudGuideDismissed,
    updateCollapsedPopupKind,
  ]);

  const openWelcomeGuide = useCallback(
    (focus: boolean) => {
      if (!showWelcomeGuide) return;
      clearWelcomeGuideTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        const dotEl = welcomeGuideDotRef.current;
        if (!dotEl) return;
        resetCollapsedOverflowState(true);
        const rect = dotEl.getBoundingClientRect();
        updateCollapsedPopupKind("welcome-guide");
        fireAndForget(
          notePopupBridge.show({
            kind: "welcome-guide",
            anchorX: rect.left,
            anchorY: rect.top,
            anchorWidth: rect.width,
            anchorHeight: rect.height,
            align: "start",
            width: 268,
            height: 118,
            focus,
            payload: {
              color: noteColor,
            },
          })
        );
      } else {
        const dotEl = welcomeGuideDotRef.current;
        if (dotEl && typeof window !== "undefined") {
          const rect = dotEl.getBoundingClientRect();
          const maxLeft = Math.max(8, window.innerWidth - 272);
          setWelcomeGuidePopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
        }
        setWelcomeGuideOpen(true);
      }
    },
    [
      clearWelcomeGuideTimers,
      collapsedRef,
      noteColor,
      resetCollapsedOverflowState,
      showWelcomeGuide,
      updateCollapsedPopupKind,
    ]
  );

  const scheduleWelcomeGuideClose = useCallback(() => {
    clearWelcomeGuideTimers();
    welcomeGuideCloseTimerRef.current = setTimeout(() => {
      welcomeGuideCloseTimerRef.current = null;
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          !welcomeGuidePopupHoveredRef.current &&
          collapsedPopupKindRef.current === "welcome-guide"
        ) {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        }
      } else {
        setWelcomeGuideOpen(false);
      }
    }, 220);
  }, [clearWelcomeGuideTimers, collapsedPopupKindRef, collapsedRef, updateCollapsedPopupKind]);

  const handleWelcomeGuideDotPointerDown = useCallback(
    (e: ReactPointerEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      suppressPopupReopenKindRef.current =
        collapsedRef.current &&
        isTauriRuntime() &&
        collapsedPopupKindRef.current === "welcome-guide"
          ? "welcome-guide"
          : null;
    },
    [collapsedPopupKindRef, collapsedRef, suppressPopupReopenKindRef]
  );

  const handleWelcomeGuideDotEnter = useCallback(() => {
    if (!showWelcomeGuide) return;
    clearWelcomeGuideTimers();
    welcomeGuideOpenTimerRef.current = setTimeout(() => {
      welcomeGuideOpenTimerRef.current = null;
      openWelcomeGuide(false);
    }, 160);
  }, [clearWelcomeGuideTimers, openWelcomeGuide, showWelcomeGuide]);

  const handleWelcomeGuideDotLeave = useCallback(() => {
    if (welcomeGuideOpenTimerRef.current) {
      clearTimeout(welcomeGuideOpenTimerRef.current);
      welcomeGuideOpenTimerRef.current = null;
    }
    scheduleWelcomeGuideClose();
  }, [scheduleWelcomeGuideClose]);

  const handleWelcomeGuideDotClick = useCallback(
    (e: ReactMouseEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      const suppressed = suppressPopupReopenKindRef.current;
      suppressPopupReopenKindRef.current = null;
      if (!showWelcomeGuide) return;
      clearWelcomeGuideTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        if (suppressed === "welcome-guide" || collapsedPopupKindRef.current === "welcome-guide") {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        } else {
          openWelcomeGuide(true);
        }
      } else {
        setWelcomeGuideOpen((v) => {
          if (!v && welcomeGuideDotRef.current && typeof window !== "undefined") {
            const rect = welcomeGuideDotRef.current.getBoundingClientRect();
            const maxLeft = Math.max(8, window.innerWidth - 272);
            setWelcomeGuidePopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
          }
          return !v;
        });
      }
    },
    [
      clearWelcomeGuideTimers,
      collapsedPopupKindRef,
      collapsedRef,
      openWelcomeGuide,
      showWelcomeGuide,
      suppressPopupReopenKindRef,
      updateCollapsedPopupKind,
    ]
  );

  const closeExpandedStatusPopups = useCallback(() => {
    setSyncAlertOpen(false);
    setWelcomeGuideOpen(false);
  }, []);

  return {
    syncAlert,
    syncAlertOpen,
    syncAlertPopoverLeft,
    syncAlertDotRef,
    syncAlertPopoverRef,
    syncAlertPopupHoveredRef,
    showWelcomeGuide,
    welcomeGuideOpen,
    welcomeGuidePopoverLeft,
    welcomeGuideDotRef,
    welcomeGuidePopoverRef,
    welcomeGuidePopupHoveredRef,
    normalSyncTooltip,
    clearSyncAlertTimers,
    clearWelcomeGuideTimers,
    scheduleSyncAlertClose,
    scheduleWelcomeGuideClose,
    handleSyncAlertPrimary,
    handleSyncAlertDismiss,
    handleSyncAlertDotPointerDown,
    handleSyncAlertDotEnter,
    handleSyncAlertDotLeave,
    handleSyncAlertDotClick,
    handleWelcomeGuideLogin,
    handleWelcomeGuideDismiss,
    handleWelcomeGuideDotPointerDown,
    handleWelcomeGuideDotEnter,
    handleWelcomeGuideDotLeave,
    handleWelcomeGuideDotClick,
    closeExpandedStatusPopups,
  };
}
