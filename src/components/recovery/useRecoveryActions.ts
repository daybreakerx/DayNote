import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { useCallback } from "react";
import { recoveryBridge } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import { type ActionFeedback, getErrorMessage } from "./recoveryStyles";

interface UseRecoveryActionsParams {
  mountedRef: MutableRefObject<boolean>;
  isUpdateLocked: boolean;
  confirmReset: "layout" | "settings" | null;
  setConfirmReset: Dispatch<SetStateAction<"layout" | "settings" | null>>;
  setBusyAction: Dispatch<SetStateAction<string | null>>;
  setFeedback: Dispatch<SetStateAction<ActionFeedback | null>>;
}

export function useRecoveryActions({
  mountedRef,
  isUpdateLocked,
  confirmReset,
  setConfirmReset,
  setBusyAction,
  setFeedback,
}: UseRecoveryActionsParams) {
  const { t } = useI18n();

  const handleOpenNotesDir = useCallback(async () => {
    setFeedback(null);
    try {
      await recoveryBridge.openNotesDir();
    } catch (error) {
      setFeedback({
        tone: "error",
        text: t("recovery.actions.failed", { error: getErrorMessage(error) }),
      });
    }
  }, [setFeedback, t]);

  const handleOpenLogsDir = useCallback(async () => {
    setFeedback(null);
    try {
      await recoveryBridge.openLogsDir();
    } catch (error) {
      setFeedback({
        tone: "error",
        text: t("recovery.actions.failed", { error: getErrorMessage(error) }),
      });
    }
  }, [setFeedback, t]);

  const handleToggleConfirmReset = useCallback(
    (target: "layout" | "settings") => {
      setFeedback(null);
      setConfirmReset((prev) => (prev === target ? null : target));
    },
    [setConfirmReset, setFeedback]
  );

  const handleCancelConfirmReset = useCallback(() => {
    setConfirmReset(null);
  }, [setConfirmReset]);

  const handleConfirmReset = useCallback(async () => {
    if (!confirmReset) return;
    const target = confirmReset;
    setBusyAction(target);
    setFeedback(null);
    try {
      if (target === "layout") {
        const backup = await recoveryBridge.resetLayout();
        if (mountedRef.current) {
          setFeedback({
            tone: "success",
            text: backup
              ? t("recovery.actions.resetLayoutDone", { backup })
              : t("recovery.actions.resetLayoutAlreadyEmpty"),
          });
        }
      } else {
        const backup = await recoveryBridge.resetSettings();
        if (mountedRef.current) {
          setFeedback({
            tone: "success",
            text: backup
              ? t("recovery.actions.resetSettingsDone", { backup })
              : t("recovery.actions.resetSettingsAlreadyEmpty"),
          });
        }
      }
    } catch (error) {
      if (mountedRef.current) {
        setFeedback({
          tone: "error",
          text: t("recovery.actions.failed", { error: getErrorMessage(error) }),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyAction(null);
        setConfirmReset(null);
      }
    }
  }, [confirmReset, mountedRef, setBusyAction, setConfirmReset, setFeedback, t]);

  const handleRelaunchNormal = useCallback(async () => {
    setBusyAction("relaunch");
    setFeedback(null);
    try {
      await recoveryBridge.relaunchNormal();
    } catch (error) {
      if (mountedRef.current) {
        setBusyAction(null);
        setFeedback({
          tone: "error",
          text: t("recovery.actions.failed", { error: getErrorMessage(error) }),
        });
      }
    }
  }, [mountedRef, setBusyAction, setFeedback, t]);

  const handleQuit = useCallback(() => {
    if (isUpdateLocked) return;
    void recoveryBridge.quitApp();
  }, [isUpdateLocked]);

  return {
    handleOpenNotesDir,
    handleOpenLogsDir,
    handleToggleConfirmReset,
    handleCancelConfirmReset,
    handleConfirmReset,
    handleRelaunchNormal,
    handleQuit,
  };
}
