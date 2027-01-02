import { Loader2, Play, ShieldAlert, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { recoveryBridge, updaterBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
import {
  isWin10CssFrame,
  useRevealUtilityWindow,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import type { RecoverySnapshot } from "../types/recovery";
import type { UpdateStatusPayload } from "../types/updater";
import {
  RecoveryCrashLogCard,
  RecoverySummaryCard,
} from "./recovery/RecoveryDiagnosticsCard";
import { RecoveryResetActions } from "./recovery/RecoveryResetActions";
import { RecoveryUpdateCard } from "./recovery/RecoveryUpdateCard";
import {
  AUTO_UPDATE_COUNTDOWN_SECS,
  type ActionFeedback,
  getErrorMessage,
  PRIMARY_BUTTON_CLASS,
  RECOVERY_THEME,
  SCROLLABLE_CLASS,
  SECONDARY_BUTTON_CLASS,
} from "./recovery/recoveryStyles";
import { useRecoveryActions } from "./recovery/useRecoveryActions";
import { Tooltip } from "./ui/Tooltip";

export function RecoveryWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [snapshot, setSnapshot] = useState<RecoverySnapshot | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatusPayload>({
    status: "idle",
    currentVersion: "0.2.2",
  });
  const [countdown, setCountdown] = useState<number>(
    AUTO_UPDATE_COUNTDOWN_SECS
  );
  const [autoUpdateCancelled, setAutoUpdateCancelled] = useState(false);
  const [confirmReset, setConfirmReset] = useState<"layout" | "settings" | null>(
    null
  );
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<ActionFeedback | null>(null);

  const mountedRef = useRef(true);
  const checkedUpdatesRef = useRef(false);
  const installTriggeredRef = useRef(false);

  useRevealUtilityWindow(snapshot !== null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const runUpdateCheck = useCallback(async () => {
    setUpdateStatus((prev) => ({
      status: "checking",
      currentVersion: prev.currentVersion,
    }));
    try {
      const next = await updaterBridge.checkForUpdates();
      if (mountedRef.current) {
        setUpdateStatus(next);
      }
    } catch (error) {
      if (mountedRef.current) {
        setUpdateStatus((prev) => ({
          status: "error",
          currentVersion: prev.currentVersion,
          message: getErrorMessage(error),
        }));
      }
    }
  }, []);

  const handleInstallUpdate = useCallback(async () => {
    installTriggeredRef.current = true;
    setBusyAction("install");
    try {
      await updaterBridge.installUpdate();
    } catch (error) {
      installTriggeredRef.current = false;
      if (mountedRef.current) {
        setUpdateStatus((prev) =>
          prev.status === "error"
            ? prev
            : {
                status: "error",
                currentVersion: prev.currentVersion,
                message: getErrorMessage(error),
                canRetryDownload: true,
              },
        );
      }
    } finally {
      if (mountedRef.current) {
        setBusyAction(null);
      }
    }
  }, []);

  // Load RecoverySnapshot, subscribe to updater events, and trigger 0s update check on non-MSIX.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    const init = async () => {
      try {
        const off = await updaterBridge.subscribeStatus((payload) => {
          if (active) setUpdateStatus(payload);
        });
        if (active) {
          unlisten = off;
        } else {
          off();
        }
      } catch {
        // Event subscription is best-effort
      }

      try {
        const state = await recoveryBridge.getState();
        if (!active) return;
        setSnapshot(state);
        setUpdateStatus((prev) => ({
          ...prev,
          currentVersion: state.currentVersion,
        }));

        if (!state.isMsix && !checkedUpdatesRef.current) {
          checkedUpdatesRef.current = true;
          void runUpdateCheck();
        } else if (state.isMsix) {
          setUpdateStatus({
            status: "storeManaged",
            currentVersion: state.currentVersion,
          });
        }
      } catch (error) {
        if (!active) return;
        setFeedback({
          tone: "error",
          text: t("recovery.actions.failed", { error: getErrorMessage(error) }),
        });
      }
    };

    void init();
    return () => {
      active = false;
      unlisten?.();
    };
  }, [runUpdateCheck, t]);

  const shouldAutoHeal =
    Boolean(snapshot) &&
    !snapshot?.isMsix &&
    snapshot?.reason === "crashLoop" &&
    updateStatus.status === "available" &&
    !autoUpdateCancelled;

  // Reset countdown whenever a new available update arrives in crashLoop auto-heal mode.
  useEffect(() => {
    if (!shouldAutoHeal) return;
    if (countdown <= 0) {
      if (!installTriggeredRef.current) {
        void handleInstallUpdate();
      }
      return;
    }
    const timer = window.setTimeout(() => {
      setCountdown((prev) => Math.max(0, prev - 1));
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [shouldAutoHeal, countdown, handleInstallUpdate]);

  const isUpdateLocked =
    updateStatus.status === "downloading" ||
    updateStatus.status === "installing" ||
    busyAction === "install";

  const {
    handleOpenNotesDir,
    handleOpenLogsDir,
    handleToggleConfirmReset,
    handleCancelConfirmReset,
    handleConfirmReset,
    handleRelaunchNormal,
    handleQuit,
  } = useRecoveryActions({
    mountedRef,
    isUpdateLocked,
    confirmReset,
    setConfirmReset,
    setBusyAction,
    setFeedback,
  });

  const version = snapshot?.currentVersion ?? updateStatus.currentVersion;

  const reasonHeadline = (() => {
    switch (snapshot?.reason) {
      case "crashLoop":
        return t("recovery.reason.crashLoop", {
          count: Math.max(2, snapshot.consecutiveCrashes),
        });
      case "cliFlag":
        return t("recovery.reason.cliFlag");
      case "shiftKey":
        return t("recovery.reason.shiftKey");
      default:
        return t("recovery.reason.default");
    }
  })();

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex h-full w-full select-none flex-col overflow-hidden border ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: RECOVERY_THEME.background,
          color: RECOVERY_THEME.text,
          borderColor: RECOVERY_THEME.border,
        }}
      >
        <style>{`@keyframes daynote-recovery-indeterminate {
          0% { transform: translateX(-120%); }
          100% { transform: translateX(320%); }
        }`}</style>

        <header
          data-tauri-drag-region
          className="flex h-10 shrink-0 items-center justify-between border-b px-3"
          style={{
            backgroundColor: RECOVERY_THEME.header,
            borderColor: RECOVERY_THEME.border,
          }}
        >
          <div data-tauri-drag-region className="flex min-w-0 items-center gap-2">
            <span
              data-tauri-drag-region
              className="flex h-5 w-5 shrink-0 items-center justify-center"
            >
              <ShieldAlert
                className="h-4 w-4"
                style={{ color: RECOVERY_THEME.accent }}
              />
            </span>
            <span
              data-tauri-drag-region
              className="truncate text-[13px] font-semibold tracking-tight"
            >
              {t("recovery.windowTitle")}
            </span>
            <span
              data-tauri-drag-region
              className="shrink-0 rounded-full px-1.5 py-0.5 text-[10px] font-medium leading-none"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.14)",
                color: RECOVERY_THEME.accent,
              }}
            >
              v{version}
            </span>
          </div>
          <Tooltip
            content={t("common.close")}
            align="end"
            disabled={isUpdateLocked}
          >
            <button
              type="button"
              aria-label={t("common.close")}
              disabled={isUpdateLocked}
              onClick={handleQuit}
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition enabled:hover:bg-black/10 disabled:cursor-not-allowed disabled:opacity-35"
              style={{ color: RECOVERY_THEME.muted }}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>
        </header>

        <main
          className={`flex min-h-0 flex-1 flex-col gap-3 p-4 ${SCROLLABLE_CLASS}`}
        >
          {/* Crash summary & data safety reassurance */}
          <RecoverySummaryCard reasonHeadline={reasonHeadline} />

          {/* Self-healing auto-update section */}
          <RecoveryUpdateCard
            isMsix={Boolean(snapshot?.isMsix)}
            updateStatus={updateStatus}
            shouldAutoHeal={shouldAutoHeal}
            countdown={countdown}
            busyAction={busyAction}
            onRunUpdateCheck={runUpdateCheck}
            onInstallUpdate={handleInstallUpdate}
            onCancelAutoUpdate={() => setAutoUpdateCancelled(true)}
          />

          {/* Collapsible recent crash log excerpt */}
          {snapshot?.lastCrashExcerpt && (
            <RecoveryCrashLogCard excerpt={snapshot.lastCrashExcerpt} />
          )}

          {/* Recovery actions grid */}
          <RecoveryResetActions
            isUpdateLocked={isUpdateLocked}
            busyAction={busyAction}
            confirmReset={confirmReset}
            feedback={feedback}
            onOpenNotesDir={handleOpenNotesDir}
            onOpenLogsDir={handleOpenLogsDir}
            onToggleConfirmReset={handleToggleConfirmReset}
            onCancelConfirmReset={handleCancelConfirmReset}
            onConfirmReset={handleConfirmReset}
          />
        </main>

        <footer
          className="flex shrink-0 items-center justify-between gap-2 border-t px-4 py-3"
          style={{
            backgroundColor: RECOVERY_THEME.header,
            borderColor: RECOVERY_THEME.border,
          }}
        >
          <button
            type="button"
            className={`${SECONDARY_BUTTON_CLASS} px-4`}
            disabled={isUpdateLocked || busyAction === "relaunch"}
            onClick={handleQuit}
          >
            {t("recovery.footer.quit")}
          </button>
          <button
            type="button"
            className={`${PRIMARY_BUTTON_CLASS} flex-1`}
            disabled={isUpdateLocked || busyAction === "relaunch"}
            onClick={() => void handleRelaunchNormal()}
          >
            {busyAction === "relaunch" ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Play className="h-3.5 w-3.5" />
            )}
            {t("recovery.footer.relaunch")}
          </button>
        </footer>
      </div>
    </Win10FrameWrapper>
  );
}
