import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  FileText,
  FolderOpen,
  LayoutGrid,
  Loader2,
  Play,
  RotateCcw,
  ShieldAlert,
  Sparkles,
  Store,
  X,
} from "lucide-react";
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
import { Tooltip } from "./Tooltip";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  surface: "rgba(255, 255, 255, 0.48)",
  text: "#23201A",
  muted: "#7A725A",
  accent: "#E8844E",
} as const;

const AUTO_UPDATE_COUNTDOWN_SECS = 5;

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-8 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-8 items-center justify-center gap-1.5 rounded-lg border border-[#E7DDB0] bg-[#F5EDC0] px-3 text-xs font-medium text-[#23201A] transition hover:bg-[#EFE5B5] active:bg-[#E8DDA9] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-60";

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

function formatMegabytes(bytes: number): string {
  const safeBytes = Number.isFinite(bytes) ? Math.max(0, bytes) : 0;
  return `${(safeBytes / (1024 * 1024)).toFixed(1)} MB`;
}

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface ActionFeedback {
  tone: "success" | "error";
  text: string;
}

export function RecoveryWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [snapshot, setSnapshot] = useState<RecoverySnapshot | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatusPayload>({
    status: "idle",
    currentVersion: "0.2.2",
  });
  const [countdown, setCountdown] = useState<number>(AUTO_UPDATE_COUNTDOWN_SECS);
  const [autoUpdateCancelled, setAutoUpdateCancelled] = useState(false);
  const [logExpanded, setLogExpanded] = useState(false);
  const [logCopied, setLogCopied] = useState(false);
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
        setUpdateStatus((prev) => ({
          status: "error",
          currentVersion: prev.currentVersion,
          message: getErrorMessage(error),
        }));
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
  }, [t]);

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
  }, [t]);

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
  }, [confirmReset, t]);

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
  }, [t]);

  const handleQuit = useCallback(() => {
    if (isUpdateLocked) return;
    void recoveryBridge.quitApp();
  }, [isUpdateLocked]);

  const handleCopyExcerpt = useCallback(async () => {
    if (!snapshot?.lastCrashExcerpt) return;
    try {
      await navigator.clipboard.writeText(snapshot.lastCrashExcerpt);
      setLogCopied(true);
      window.setTimeout(() => {
        if (mountedRef.current) setLogCopied(false);
      }, 1500);
    } catch {
      // Clipboard may be unavailable in some environments
    }
  }, [snapshot?.lastCrashExcerpt]);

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

  const renderUpdateSection = () => {
    if (snapshot?.isMsix || updateStatus.status === "storeManaged") {
      return (
        <section
          className="rounded-xl border p-3"
          style={{
            backgroundColor: THEME.surface,
            borderColor: THEME.border,
          }}
        >
          <div className="flex items-start gap-2.5">
            <div
              className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
              style={{ backgroundColor: "rgba(232, 132, 78, 0.14)" }}
            >
              <Store className="h-4 w-4" style={{ color: THEME.accent }} />
            </div>
            <div className="min-w-0 flex-1 space-y-1.5">
              <div className="text-xs font-semibold">
                {t("recovery.update.msixTitle")}
              </div>
              <p className="text-[11px] leading-relaxed" style={{ color: THEME.muted }}>
                {t("recovery.update.msixDesc")}
              </p>
              <button
                type="button"
                className={PRIMARY_BUTTON_CLASS}
                onClick={() => void updaterBridge.openStorePage()}
              >
                <Store className="h-3.5 w-3.5" />
                {t("recovery.update.openStore")}
              </button>
            </div>
          </div>
        </section>
      );
    }

    switch (updateStatus.status) {
      case "idle":
      case "checking":
        return (
          <section
            className="flex items-center gap-2 rounded-xl border px-3 py-2 text-xs"
            style={{
              backgroundColor: THEME.surface,
              borderColor: THEME.border,
              color: THEME.muted,
            }}
          >
            <Loader2
              className="h-3.5 w-3.5 shrink-0 animate-spin"
              style={{ color: THEME.accent }}
            />
            <span>{t("recovery.update.checking")}</span>
          </section>
        );

      case "upToDate":
        return (
          <section
            className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
            style={{
              backgroundColor: THEME.surface,
              borderColor: THEME.border,
              color: THEME.muted,
            }}
          >
            <div className="flex min-w-0 items-center gap-2">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-[#2F6F4E]" />
              <span className="truncate">
                {t("recovery.update.upToDate", {
                  version: updateStatus.currentVersion,
                })}
              </span>
            </div>
            <button
              type="button"
              onClick={() => void runUpdateCheck()}
              className="shrink-0 text-[11px] font-medium underline-offset-2 hover:underline"
              style={{ color: THEME.accent }}
            >
              {t("recovery.update.recheck")}
            </button>
          </section>
        );

      case "error":
        return (
          <section
            className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
            style={{
              backgroundColor: THEME.surface,
              borderColor: THEME.border,
              color: THEME.muted,
            }}
          >
            <div className="flex min-w-0 items-center gap-2">
              <AlertCircle
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: THEME.accent }}
              />
              <span className="truncate">
                {t("recovery.update.error", { message: updateStatus.message })}
              </span>
            </div>
            <button
              type="button"
              onClick={() =>
                void (updateStatus.canRetryDownload
                  ? handleInstallUpdate()
                  : runUpdateCheck())
              }
              className="shrink-0 text-[11px] font-medium underline-offset-2 hover:underline"
              style={{ color: THEME.accent }}
            >
              {t("common.retry")}
            </button>
          </section>
        );

      case "available":
        return (
          <section
            className="rounded-xl border p-3 shadow-xs"
            style={{
              backgroundColor: shouldAutoHeal
                ? "rgba(232, 132, 78, 0.11)"
                : THEME.surface,
              borderColor: shouldAutoHeal ? "rgba(232, 132, 78, 0.55)" : THEME.border,
            }}
          >
            <div className="flex items-start gap-2.5">
              <div
                className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
                style={{ backgroundColor: "rgba(232, 132, 78, 0.18)" }}
              >
                <Sparkles className="h-4 w-4" style={{ color: THEME.accent }} />
              </div>
              <div className="min-w-0 flex-1 space-y-1.5">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="text-xs font-semibold">
                    {shouldAutoHeal
                      ? t("recovery.update.autoTitle", {
                          version: updateStatus.version,
                        })
                      : t("recovery.update.availableTitle", {
                          version: updateStatus.version,
                        })}
                  </span>
                  <span
                    className="rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                    style={{
                      backgroundColor: "rgba(232, 132, 78, 0.16)",
                      color: THEME.accent,
                    }}
                  >
                    v{updateStatus.currentVersion} → v{updateStatus.version}
                  </span>
                </div>

                <p className="text-[11px] leading-relaxed" style={{ color: THEME.muted }}>
                  {shouldAutoHeal
                    ? t("recovery.update.autoCountdown", { seconds: countdown })
                    : t("recovery.update.availableDesc")}
                </p>

                {updateStatus.body && updateStatus.body.trim().length > 0 && (
                  <div
                    className={`max-h-14 whitespace-pre-wrap rounded-md border px-2 py-1 text-[11px] leading-snug ${SCROLLABLE_CLASS}`}
                    style={{
                      backgroundColor: "rgba(255, 255, 255, 0.45)",
                      borderColor: THEME.border,
                      color: THEME.muted,
                    }}
                  >
                    {updateStatus.body.trim()}
                  </div>
                )}

                <div className="flex items-center gap-2 pt-0.5">
                  <button
                    type="button"
                    className={PRIMARY_BUTTON_CLASS}
                    disabled={busyAction !== null}
                    onClick={() => {
                      setAutoUpdateCancelled(true);
                      void handleInstallUpdate();
                    }}
                  >
                    <Download className="h-3.5 w-3.5" />
                    {t("recovery.update.installNow")}
                  </button>
                  {shouldAutoHeal && (
                    <button
                      type="button"
                      className={SECONDARY_BUTTON_CLASS}
                      onClick={() => setAutoUpdateCancelled(true)}
                    >
                      {t("recovery.update.cancelAuto")}
                    </button>
                  )}
                </div>
              </div>
            </div>
          </section>
        );

      case "downloading": {
        const total = updateStatus.total;
        const hasTotal = total !== null && total > 0;
        const percent = hasTotal
          ? Math.min(
              100,
              Math.max(0, Math.round((updateStatus.downloaded / total) * 100))
            )
          : null;
        const progressText = hasTotal
          ? t("updater.downloadedTotal", {
              downloaded: formatMegabytes(updateStatus.downloaded),
              total: formatMegabytes(total),
            })
          : t("updater.downloadedOnly", {
              downloaded: formatMegabytes(updateStatus.downloaded),
            });
        return (
          <section
            className="space-y-2 rounded-xl border p-3"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.08)",
              borderColor: "rgba(232, 132, 78, 0.45)",
            }}
          >
            <div className="flex items-center justify-between gap-2 text-xs font-semibold">
              <span className="flex items-center gap-1.5">
                <Download
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: THEME.accent }}
                />
                {t("recovery.update.downloading", {
                  version: updateStatus.version,
                })}
              </span>
              {percent !== null && (
                <span
                  className="tabular-nums"
                  style={{ color: THEME.accent }}
                >
                  {percent}%
                </span>
              )}
            </div>
            <div
              role="progressbar"
              aria-label={t("updater.downloadingAria")}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={percent ?? undefined}
              className="relative h-2 w-full overflow-hidden rounded-full"
              style={{ backgroundColor: THEME.border }}
            >
              {percent !== null ? (
                <div
                  className="h-full rounded-full transition-[width] duration-300 ease-out"
                  style={{
                    width: `${percent}%`,
                    backgroundColor: THEME.accent,
                  }}
                />
              ) : (
                <div
                  className="h-full w-1/3 rounded-full"
                  style={{
                    backgroundColor: THEME.accent,
                    animation:
                      "daynote-recovery-indeterminate 1.4s ease-in-out infinite",
                  }}
                />
              )}
            </div>
            <p className="text-[11px] tabular-nums" style={{ color: THEME.muted }}>
              {progressText}
            </p>
          </section>
        );
      }

      case "readyToInstall":
        return (
          <section
            className="rounded-xl border p-3 shadow-xs"
            style={{
              backgroundColor: "rgba(47, 111, 78, 0.08)",
              borderColor: "rgba(47, 111, 78, 0.38)",
            }}
          >
            <div className="flex items-start gap-2.5">
              <div
                className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
                style={{ backgroundColor: "rgba(47, 111, 78, 0.14)" }}
              >
                <CheckCircle2 className="h-4 w-4 text-[#2F6F4E]" />
              </div>
              <div className="min-w-0 flex-1 space-y-1.5">
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="text-xs font-semibold">
                    {t("recovery.update.readyTitle", {
                      version: updateStatus.version,
                    })}
                  </span>
                  <span
                    className="rounded-full px-1.5 py-0.5 text-[10px] font-semibold"
                    style={{
                      backgroundColor: "rgba(47, 111, 78, 0.14)",
                      color: "#2F6F4E",
                    }}
                  >
                    v{updateStatus.currentVersion} → v{updateStatus.version}
                  </span>
                </div>
                <p
                  className="text-[11px] leading-relaxed"
                  style={{ color: THEME.muted }}
                >
                  {t("recovery.update.readyDesc")}
                </p>
                <div className="flex items-center gap-2 pt-0.5">
                  <button
                    type="button"
                    className={PRIMARY_BUTTON_CLASS}
                    disabled={busyAction !== null}
                    onClick={() => void handleInstallUpdate()}
                  >
                    <Download className="h-3.5 w-3.5" />
                    {t("updater.restartAndInstall")}
                  </button>
                </div>
              </div>
            </div>
          </section>
        );

      case "installing":
        return (
          <section
            className="flex items-center gap-2.5 rounded-xl border p-3 text-xs font-medium"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.08)",
              borderColor: "rgba(232, 132, 78, 0.45)",
            }}
          >
            <Loader2
              className="h-4 w-4 shrink-0 animate-spin"
              style={{ color: THEME.accent }}
            />
            <span>{t("recovery.update.installing")}</span>
          </section>
        );
    }
  };

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex h-full w-full select-none flex-col overflow-hidden border ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: THEME.background,
          color: THEME.text,
          borderColor: THEME.border,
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
            backgroundColor: THEME.header,
            borderColor: THEME.border,
          }}
        >
          <div data-tauri-drag-region className="flex min-w-0 items-center gap-2">
            <span
              data-tauri-drag-region
              className="flex h-5 w-5 shrink-0 items-center justify-center"
            >
              <ShieldAlert
                className="h-4 w-4"
                style={{ color: THEME.accent }}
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
                color: THEME.accent,
              }}
            >
              v{version}
            </span>
          </div>
          <Tooltip content={t("common.close")} align="end" disabled={isUpdateLocked}>
            <button
              type="button"
              aria-label={t("common.close")}
              disabled={isUpdateLocked}
              onClick={handleQuit}
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition enabled:hover:bg-black/10 disabled:cursor-not-allowed disabled:opacity-35"
              style={{ color: THEME.muted }}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>
        </header>

        <main
          className={`flex min-h-0 flex-1 flex-col gap-3 p-4 ${SCROLLABLE_CLASS}`}
        >
          {/* Crash summary & data safety reassurance */}
          <section
            className="rounded-xl border p-3"
            style={{
              backgroundColor: THEME.surface,
              borderColor: THEME.border,
            }}
          >
            <h1 className="text-[13px] font-semibold leading-snug">
              {reasonHeadline}
            </h1>
            <p
              className="mt-1 text-[11px] leading-relaxed"
              style={{ color: THEME.muted }}
            >
              {t("recovery.notesSafeHint")}
            </p>
          </section>

          {/* Self-healing auto-update section */}
          {renderUpdateSection()}

          {/* Collapsible recent crash log excerpt */}
          {snapshot?.lastCrashExcerpt && (
            <section
              className="rounded-xl border"
              style={{
                backgroundColor: THEME.surface,
                borderColor: THEME.border,
              }}
            >
              <div className="flex items-center justify-between px-3 py-2">
                <button
                  type="button"
                  onClick={() => setLogExpanded((prev) => !prev)}
                  className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-xs font-medium"
                  style={{ color: THEME.text }}
                >
                  {logExpanded ? (
                    <ChevronDown
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: THEME.muted }}
                    />
                  ) : (
                    <ChevronRight
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: THEME.muted }}
                    />
                  )}
                  <span className="truncate">
                    {logExpanded
                      ? t("recovery.log.toggleHide")
                      : t("recovery.log.toggleShow")}
                  </span>
                </button>
                {logExpanded && (
                  <button
                    type="button"
                    onClick={() => void handleCopyExcerpt()}
                    className="ml-2 inline-flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium transition hover:bg-black/5"
                    style={{ color: THEME.muted }}
                  >
                    {logCopied ? (
                      <>
                        <Check className="h-3 w-3 text-[#2F6F4E]" />
                        {t("common.copied")}
                      </>
                    ) : (
                      <>
                        <Copy className="h-3 w-3" />
                        {t("common.copy")}
                      </>
                    )}
                  </button>
                )}
              </div>
              {logExpanded && (
                <pre
                  className={`mx-3 mb-2.5 max-h-28 select-text whitespace-pre-wrap break-all rounded-lg border p-2 font-mono text-[10.5px] leading-relaxed ${SCROLLABLE_CLASS}`}
                  style={{
                    backgroundColor: "rgba(35, 32, 26, 0.04)",
                    borderColor: THEME.border,
                    color: THEME.muted,
                  }}
                >
                  {snapshot.lastCrashExcerpt}
                </pre>
              )}
            </section>
          )}

          {/* Recovery actions grid */}
          <section className="space-y-2">
            <h2
              className="px-0.5 text-[11px] font-semibold uppercase tracking-wide"
              style={{ color: THEME.muted }}
            >
              {t("recovery.actions.title")}
            </h2>
            <div className="grid grid-cols-2 gap-2">
              <button
                type="button"
                disabled={isUpdateLocked}
                onClick={() => void handleOpenNotesDir()}
                className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
                style={{
                  backgroundColor: THEME.surface,
                  borderColor: THEME.border,
                }}
              >
                <FolderOpen
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: THEME.accent }}
                />
                <div className="min-w-0">
                  <div className="text-xs font-semibold leading-tight">
                    {t("recovery.actions.openNotes")}
                  </div>
                  <div
                    className="mt-0.5 text-[11px] leading-snug"
                    style={{ color: THEME.muted }}
                  >
                    {t("recovery.actions.openNotesDesc")}
                  </div>
                </div>
              </button>

              <button
                type="button"
                disabled={isUpdateLocked}
                onClick={() => void handleOpenLogsDir()}
                className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
                style={{
                  backgroundColor: THEME.surface,
                  borderColor: THEME.border,
                }}
              >
                <FileText
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: THEME.accent }}
                />
                <div className="min-w-0">
                  <div className="text-xs font-semibold leading-tight">
                    {t("recovery.actions.openLogs")}
                  </div>
                  <div
                    className="mt-0.5 text-[11px] leading-snug"
                    style={{ color: THEME.muted }}
                  >
                    {t("recovery.actions.openLogsDesc")}
                  </div>
                </div>
              </button>

              <button
                type="button"
                disabled={isUpdateLocked || busyAction !== null}
                onClick={() => {
                  setFeedback(null);
                  setConfirmReset((prev) => (prev === "layout" ? null : "layout"));
                }}
                className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
                style={{
                  backgroundColor:
                    confirmReset === "layout"
                      ? "rgba(232, 132, 78, 0.12)"
                      : THEME.surface,
                  borderColor:
                    confirmReset === "layout"
                      ? "rgba(232, 132, 78, 0.55)"
                      : THEME.border,
                }}
              >
                <LayoutGrid
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: THEME.accent }}
                />
                <div className="min-w-0">
                  <div className="text-xs font-semibold leading-tight">
                    {t("recovery.actions.resetLayout")}
                  </div>
                  <div
                    className="mt-0.5 text-[11px] leading-snug"
                    style={{ color: THEME.muted }}
                  >
                    {t("recovery.actions.resetLayoutDesc")}
                  </div>
                </div>
              </button>

              <button
                type="button"
                disabled={isUpdateLocked || busyAction !== null}
                onClick={() => {
                  setFeedback(null);
                  setConfirmReset((prev) =>
                    prev === "settings" ? null : "settings"
                  );
                }}
                className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
                style={{
                  backgroundColor:
                    confirmReset === "settings"
                      ? "rgba(232, 132, 78, 0.12)"
                      : THEME.surface,
                  borderColor:
                    confirmReset === "settings"
                      ? "rgba(232, 132, 78, 0.55)"
                      : THEME.border,
                }}
              >
                <RotateCcw
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: THEME.accent }}
                />
                <div className="min-w-0">
                  <div className="text-xs font-semibold leading-tight">
                    {t("recovery.actions.resetSettings")}
                  </div>
                  <div
                    className="mt-0.5 text-[11px] leading-snug"
                    style={{ color: THEME.muted }}
                  >
                    {t("recovery.actions.resetSettingsDesc")}
                  </div>
                </div>
              </button>
            </div>

            {confirmReset && (
              <div
                className="flex flex-col gap-2 rounded-xl border p-2.5"
                style={{
                  backgroundColor: "rgba(232, 132, 78, 0.1)",
                  borderColor: "rgba(232, 132, 78, 0.45)",
                }}
              >
                <p className="text-[11px] leading-relaxed" style={{ color: THEME.text }}>
                  {confirmReset === "layout"
                    ? t("recovery.actions.resetLayoutConfirm")
                    : t("recovery.actions.resetSettingsConfirm")}
                </p>
                <div className="flex items-center justify-end gap-2">
                  <button
                    type="button"
                    className={SECONDARY_BUTTON_CLASS}
                    disabled={busyAction !== null}
                    onClick={() => setConfirmReset(null)}
                  >
                    {t("common.cancel")}
                  </button>
                  <button
                    type="button"
                    className={PRIMARY_BUTTON_CLASS}
                    disabled={busyAction !== null}
                    onClick={() => void handleConfirmReset()}
                  >
                    {busyAction === confirmReset && (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    )}
                    {t("recovery.actions.confirmReset")}
                  </button>
                </div>
              </div>
            )}

            {feedback && (
              <div
                className="flex items-start gap-2 rounded-xl border px-3 py-2 text-[11px] leading-relaxed"
                style={
                  feedback.tone === "success"
                    ? {
                        backgroundColor: "rgba(47, 111, 78, 0.1)",
                        borderColor: "rgba(47, 111, 78, 0.35)",
                        color: "#22553B",
                      }
                    : {
                        backgroundColor: "rgba(209, 67, 67, 0.1)",
                        borderColor: "rgba(209, 67, 67, 0.35)",
                        color: "#9B2C2C",
                      }
                }
              >
                {feedback.tone === "success" ? (
                  <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                ) : (
                  <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                )}
                <span className="break-words">{feedback.text}</span>
              </div>
            )}
          </section>
        </main>

        <footer
          className="flex shrink-0 items-center justify-between gap-2 border-t px-4 py-3"
          style={{
            backgroundColor: THEME.header,
            borderColor: THEME.border,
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
