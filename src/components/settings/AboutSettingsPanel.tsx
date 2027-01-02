import {
  ArrowUpCircle,
  Check,
  Copy,
  Download,
  ExternalLink,
  Loader2,
  MessageSquarePlus,
  RotateCw,
  Store,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  noteBridge,
  settingsBridge,
  trayBridge,
  updaterBridge,
} from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import type { SettingsSnapshot } from "../../types/settings";
import {
  formatPrereleaseBadge,
  isPrereleaseVersion,
  isUpdateVersionSkipped,
  type UpdateStatusPayload,
} from "../../types/updater";
import { AppIcon } from "../ui/AppIcon";
import { Tooltip } from "../ui/Tooltip";
import { FeedbackModal } from "./FeedbackModal";
import {
  fireAndForget,
  getErrorMessage,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
  SettingsSwitch,
} from "./settingsUi";

const GITHUB_ISSUES_URL = "https://github.com/daybreakerx/DayNote/issues";
const WINGET_CMD = "winget install Daybreaker.DayNote";
const SCOOP_PREVIEW_CMD = "scoop install daynote/daynote";
const SCOOP_FULL_CMD =
  "scoop bucket add daynote https://github.com/daybreakerx/DayNote\nscoop install daynote/daynote";

function formatCheckedClock(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return null;
  const hours = String(parsed.getHours()).padStart(2, "0");
  const minutes = String(parsed.getMinutes()).padStart(2, "0");
  return `${hours}:${minutes}`;
}

interface AboutSettingsPanelProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
  updateStatus: UpdateStatusPayload | null;
  onModalOpenChange?: (open: boolean) => void;
}

export function AboutSettingsPanel({
  settings,
  onSettingsChange,
  updateStatus,
  onModalOpenChange,
}: AboutSettingsPanelProps) {
  const { t } = useI18n();
  const mountedRef = useRef(true);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const copiedPkgTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updatePrefsBusy, setUpdatePrefsBusy] = useState(false);
  const [updatePrefsError, setUpdatePrefsError] = useState<string | null>(null);
  const [aboutError, setAboutError] = useState<string | null>(null);
  const [copiedPkgKey, setCopiedPkgKey] = useState<"winget" | "scoop" | null>(
    null
  );
  const [feedbackOpen, setFeedbackOpen] = useState(false);

  useEffect(() => {
    onModalOpenChange?.(feedbackOpen);
    return () => {
      onModalOpenChange?.(false);
    };
  }, [feedbackOpen, onModalOpenChange]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copiedPkgTimerRef.current) {
        clearTimeout(copiedPkgTimerRef.current);
        copiedPkgTimerRef.current = null;
      }
    };
  }, []);

  const handleCopyPkgCmd = useCallback(
    (key: "winget" | "scoop", cmd: string) => {
      void navigator.clipboard?.writeText(cmd).catch(() => {});
      setCopiedPkgKey(key);
      if (copiedPkgTimerRef.current) {
        clearTimeout(copiedPkgTimerRef.current);
      }
      copiedPkgTimerRef.current = setTimeout(() => {
        copiedPkgTimerRef.current = null;
        if (mountedRef.current) setCopiedPkgKey(null);
      }, 1500);
    },
    []
  );

  const handleCheckUpdates = async () => {
    if (checkingUpdates) return;
    setCheckingUpdates(true);
    setAboutError(null);
    try {
      await trayBridge.checkUpdates();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setCheckingUpdates(false);
    }
  };

  const handleOpenUpdaterWindow = async () => {
    setAboutError(null);
    try {
      await updaterBridge.openWindow();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    }
  };

  const handleInstallReadyUpdate = async () => {
    if (installingUpdate) return;
    setInstallingUpdate(true);
    setAboutError(null);
    try {
      await updaterBridge.installReadyUpdate();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setInstallingUpdate(false);
    }
  };

  const handleToggleAutoCheckUpdates = async () => {
    const current = settingsRef.current;
    if (!current || updatePrefsBusy) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.setAutoCheckUpdates(
        !current.autoCheckUpdates
      );
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleToggleAutoDownloadUpdates = async () => {
    const current = settingsRef.current;
    if (!current || updatePrefsBusy || !current.autoCheckUpdates) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.setAutoDownloadUpdates(
        !current.autoDownloadUpdates
      );
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleToggleReceiveBetaUpdates = async () => {
    const current = settingsRef.current;
    if (!current || updatePrefsBusy) return;
    const nextEnabled = !(current.receiveBetaUpdates ?? false);
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.setReceiveBetaUpdates(nextEnabled);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
      if (
        nextEnabled ||
        (updateStatus?.status === "available" &&
          isPrereleaseVersion(updateStatus.version))
      ) {
        fireAndForget(updaterBridge.checkForUpdates());
      }
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleClearSkippedVersion = async () => {
    if (updatePrefsBusy) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.skipUpdateVersion(null);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleOpenExternal = (url: string) => {
    fireAndForget(noteBridge.openExternalUrl(url));
  };

  const handleOpenStoreReview = () => {
    fireAndForget(updaterBridge.openStoreReview());
  };

  const isStoreManaged =
    updateStatus?.status === "storeManaged" || settings.autostartMode === "msix";
  const currentPrereleaseBadge = formatPrereleaseBadge(
    updateStatus?.currentVersion
  );
  const checkedClock = formatCheckedClock(updateStatus?.lastCheckedAt);
  const availableSkipped =
    updateStatus?.status === "available" &&
    isUpdateVersionSkipped(updateStatus.version, settings.skippedUpdateVersion);

  const renderStatusBadge = () => {
    if (!updateStatus) return null;
    switch (updateStatus.status) {
      case "checking":
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              color: SETTINGS_THEME.muted,
            }}
          >
            <Loader2 className="h-3 w-3 animate-spin" />
            <span>{t("settings.about.checking")}</span>
          </span>
        );
      case "upToDate":
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              color: SETTINGS_THEME.muted,
            }}
          >
            <span>
              {checkedClock
                ? `${t("settings.about.statusUpToDate")} · ${t("settings.about.lastChecked", { time: checkedClock })}`
                : t("settings.about.statusUpToDate")}
            </span>
          </span>
        );
      case "idle":
        return checkedClock ? (
          <span
            className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              color: SETTINGS_THEME.muted,
            }}
          >
            {t("settings.about.lastChecked", {
              time: checkedClock,
            })}
          </span>
        ) : null;
      case "storeManaged":
        return (
          <span
            className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              color: SETTINGS_THEME.muted,
            }}
          >
            <span>{t("settings.about.statusStoreManaged")}</span>
          </span>
        );
      case "available":
        if (availableSkipped) {
          return (
            <span
              className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
              style={{
                backgroundColor: "rgba(80, 62, 20, 0.06)",
                color: SETTINGS_THEME.muted,
              }}
            >
              {t("settings.about.statusSkipped", {
                version: updateStatus.version,
              })}
            </span>
          );
        }
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.14)",
              color: "#C45F27",
            }}
          >
            <ArrowUpCircle className="h-3 w-3 shrink-0" />
            <span>
              {t("settings.about.statusAvailable", {
                version: updateStatus.version,
              })}
            </span>
          </span>
        );
      case "downloading": {
        const hasTotal = updateStatus.total !== null && updateStatus.total > 0;
        const pct = hasTotal
          ? Math.min(
              100,
              Math.max(
                0,
                Math.round(
                  (updateStatus.downloaded / updateStatus.total!) * 100
                )
              )
            )
          : null;
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.14)",
              color: "#C45F27",
            }}
          >
            <Download className="h-3 w-3 shrink-0" />
            <span>
              {pct !== null
                ? t("settings.about.statusDownloading", {
                    percent: pct,
                  })
                : t("settings.about.statusDownloadingNoPct")}
            </span>
          </span>
        );
      }
      case "readyToInstall":
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
            style={{
              backgroundColor: "rgba(47, 111, 78, 0.13)",
              color: "#2F6F4E",
            }}
          >
            <Check className="h-3 w-3 shrink-0" />
            <span>
              {t("settings.about.statusReady", {
                version: updateStatus.version,
              })}
            </span>
          </span>
        );
      case "installing":
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.14)",
              color: "#C45F27",
            }}
          >
            <Loader2 className="h-3 w-3 animate-spin shrink-0" />
            <span>
              {t("settings.about.statusInstalling", {
                version: updateStatus.version,
              })}
            </span>
          </span>
        );
      case "error":
        return (
          <span
            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(220, 38, 38, 0.08)",
              color: "#B91C1C",
            }}
          >
            <span>{t("settings.about.statusError")}</span>
          </span>
        );
    }
  };

  const renderPrimaryUpdateButton = () => {
    if (isStoreManaged) {
      return (
        <button
          type="button"
          onClick={() => void updaterBridge.openStorePage()}
          className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
        >
          <Store className="h-3.5 w-3.5 shrink-0" />
          <span>{t("settings.about.openStore")}</span>
        </button>
      );
    }
    if (updateStatus?.status === "readyToInstall") {
      return (
        <button
          type="button"
          disabled={installingUpdate}
          onClick={() => void handleInstallReadyUpdate()}
          className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
        >
          <RotateCw className="h-3.5 w-3.5 shrink-0" />
          <span>
            {installingUpdate
              ? t("settings.about.installing")
              : t("settings.about.restartAndInstall")}
          </span>
        </button>
      );
    }
    if (updateStatus?.status === "downloading") {
      return (
        <button
          type="button"
          onClick={() => void handleOpenUpdaterWindow()}
          className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
        >
          <Download className="h-3.5 w-3.5 shrink-0" />
          <span>{t("settings.about.viewProgress")}</span>
        </button>
      );
    }
    if (updateStatus?.status === "available" && !availableSkipped) {
      return (
        <button
          type="button"
          onClick={() => void handleOpenUpdaterWindow()}
          className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
        >
          <ArrowUpCircle className="h-3.5 w-3.5 shrink-0" />
          <span>{t("settings.about.viewUpdate")}</span>
        </button>
      );
    }
    if (updateStatus?.status === "installing") {
      return (
        <button
          type="button"
          disabled
          className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
        >
          <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
          <span>{t("settings.about.installing")}</span>
        </button>
      );
    }
    const isChecking = checkingUpdates || updateStatus?.status === "checking";
    return (
      <button
        type="button"
        disabled={isChecking}
        onClick={() => void handleCheckUpdates()}
        className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
      >
        {isChecking ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
        ) : (
          <ArrowUpCircle className="h-3.5 w-3.5 shrink-0" />
        )}
        <span>
          {isChecking
            ? t("settings.about.checking")
            : t("settings.about.checkUpdates")}
        </span>
      </button>
    );
  };

  const statusBadge = renderStatusBadge();

  return (
    <div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex items-center gap-3.5 p-4">
          <AppIcon size="lg" />
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-[16px] font-semibold leading-tight">
                DayNote
              </h3>
              {updateStatus?.currentVersion && (
                <span
                  className="rounded-full px-1.5 py-0.5 font-mono text-[10.5px] font-medium leading-none"
                  style={{
                    backgroundColor: "rgba(80, 62, 20, 0.07)",
                    color: SETTINGS_THEME.muted,
                  }}
                >
                  v{updateStatus.currentVersion}
                </span>
              )}
              {currentPrereleaseBadge && (
                <span
                  className="rounded-full px-1.5 py-0.5 text-[10px] font-semibold leading-none"
                  style={{
                    backgroundColor: "rgba(232, 132, 78, 0.16)",
                    color: "#C45F27",
                  }}
                >
                  {currentPrereleaseBadge}
                </span>
              )}
            </div>
            <p
              className="mt-1 text-[12px]"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.about.tagline")}
            </p>
            {statusBadge && (
              <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                {statusBadge}
              </div>
            )}
          </div>
          {renderPrimaryUpdateButton()}
        </div>

        {aboutError && (
          <div
            className="border-t px-4 py-2 text-[11px] font-medium text-[#B91C1C]"
            style={{
              borderColor: SETTINGS_THEME.border,
              backgroundColor: "rgba(220, 38, 38, 0.06)",
            }}
          >
            {aboutError}
          </div>
        )}
      </section>

      {!isStoreManaged && (
        <>
          <div className={GROUP_TITLE_CLASS}>
            {t("settings.about.autoUpdateGroup")}
          </div>
          <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
            <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-semibold">
                  {t("settings.about.autoCheckTitle")}
                </div>
                <p
                  className="mt-0.5 text-[11.5px] leading-relaxed"
                  style={{ color: SETTINGS_THEME.muted }}
                >
                  {t("settings.about.autoCheckDesc")}
                </p>
              </div>
              <SettingsSwitch
                checked={settings.autoCheckUpdates}
                ariaLabel={t("settings.about.autoCheckTitle")}
                disabled={updatePrefsBusy}
                onClick={() => void handleToggleAutoCheckUpdates()}
              />
            </div>

            <div
              className={`flex items-center justify-between gap-3.5 border-t px-3.5 py-3 transition-opacity ${
                settings.autoCheckUpdates ? "" : "opacity-55"
              }`}
              style={{ borderColor: SETTINGS_THEME.border }}
            >
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-semibold">
                  {t("settings.about.autoDownloadTitle")}
                </div>
                <p
                  className="mt-0.5 text-[11.5px] leading-relaxed"
                  style={{ color: SETTINGS_THEME.muted }}
                >
                  {t("settings.about.autoDownloadDesc")}
                </p>
              </div>
              <SettingsSwitch
                checked={settings.autoDownloadUpdates}
                trackActive={
                  settings.autoCheckUpdates && settings.autoDownloadUpdates
                }
                ariaLabel={t("settings.about.autoDownloadTitle")}
                disabled={updatePrefsBusy || !settings.autoCheckUpdates}
                onClick={() => void handleToggleAutoDownloadUpdates()}
              />
            </div>

            <div
              className="flex items-center justify-between gap-3.5 border-t px-3.5 py-3"
              style={{ borderColor: SETTINGS_THEME.border }}
            >
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-semibold">
                  {t("settings.about.receiveBetaTitle")}
                </div>
                <p
                  className="mt-0.5 text-[11.5px] leading-relaxed"
                  style={{ color: SETTINGS_THEME.muted }}
                >
                  {t("settings.about.receiveBetaDesc")}
                </p>
              </div>
              <SettingsSwitch
                checked={Boolean(settings.receiveBetaUpdates)}
                ariaLabel={t("settings.about.receiveBetaTitle")}
                disabled={updatePrefsBusy}
                onClick={() => void handleToggleReceiveBetaUpdates()}
              />
            </div>

            {settings.skippedUpdateVersion && (
              <div
                className="flex items-center justify-between gap-3 border-t px-3.5 py-2 text-[11.5px]"
                style={{
                  borderColor: SETTINGS_THEME.border,
                  color: SETTINGS_THEME.muted,
                }}
              >
                <span>
                  {t("settings.about.skippedHint", {
                    version: settings.skippedUpdateVersion,
                  })}
                </span>
                <button
                  type="button"
                  disabled={updatePrefsBusy}
                  onClick={() => void handleClearSkippedVersion()}
                  className="shrink-0 font-medium transition hover:underline disabled:opacity-50"
                  style={{ color: SETTINGS_THEME.accent }}
                >
                  {t("settings.about.clearSkipped")}
                </button>
              </div>
            )}

            {updatePrefsError && (
              <div
                className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                style={{
                  borderColor: SETTINGS_THEME.border,
                  backgroundColor: "rgba(220, 38, 38, 0.06)",
                }}
              >
                {updatePrefsError}
              </div>
            )}
          </section>
        </>
      )}

      <div className={GROUP_TITLE_CLASS}>{t("settings.about.linksGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex items-center justify-between gap-3 px-3.5 py-2.5 text-[12.5px]">
          <div className="min-w-0 flex-1">
            <div className="font-medium">
              {t("settings.about.inAppFeedbackLabel")}
            </div>
            <p
              className="mt-0.5 text-[11px] leading-snug"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.about.inAppFeedbackDesc")}
            </p>
          </div>
          <button
            type="button"
            onClick={() => setFeedbackOpen(true)}
            className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
          >
            <MessageSquarePlus className="h-3.5 w-3.5 shrink-0" />
            <span>{t("settings.about.inAppFeedbackBtn")}</span>
          </button>
        </div>

        <div
          className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
          style={{ borderColor: SETTINGS_THEME.border }}
        >
          <span className="font-medium">GitHub</span>
          <button
            type="button"
            onClick={() => handleOpenExternal(GITHUB_ISSUES_URL)}
            className="inline-flex items-center gap-1 text-[12px] font-medium transition hover:underline"
            style={{ color: SETTINGS_THEME.accent }}
          >
            <span>{t("settings.about.githubIssuesAction")}</span>
            <ExternalLink className="h-3 w-3 shrink-0" />
          </button>
        </div>

        <div
          className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
          style={{ borderColor: SETTINGS_THEME.border }}
        >
          <span className="font-medium">Microsoft Store</span>
          <button
            type="button"
            onClick={handleOpenStoreReview}
            className="inline-flex items-center gap-1 text-[12px] font-medium transition hover:underline"
            style={{ color: SETTINGS_THEME.accent }}
          >
            <span>{t("settings.about.storeReviewAction")}</span>
            <ExternalLink className="h-3 w-3 shrink-0" />
          </button>
        </div>

        <div
          className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
          style={{ borderColor: SETTINGS_THEME.border }}
        >
          <span className="shrink-0 font-medium">WinGet</span>
          <div className="flex min-w-0 items-center gap-1.5">
            <span
              className="truncate font-mono text-[11.5px] font-medium select-text"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {WINGET_CMD}
            </span>
            <Tooltip
              content={
                copiedPkgKey === "winget" ? t("common.copied") : t("common.copy")
              }
              align="end"
            >
              <button
                type="button"
                aria-label={t("common.copy")}
                onClick={() => handleCopyPkgCmd("winget", WINGET_CMD)}
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                style={{
                  color:
                    copiedPkgKey === "winget" ? "#047857" : SETTINGS_THEME.muted,
                }}
              >
                {copiedPkgKey === "winget" ? (
                  <Check className="h-3.5 w-3.5" />
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
              </button>
            </Tooltip>
          </div>
        </div>

        <div
          className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
          style={{ borderColor: SETTINGS_THEME.border }}
        >
          <span className="shrink-0 font-medium">Scoop</span>
          <div className="flex min-w-0 items-center gap-1.5">
            <Tooltip content={SCOOP_FULL_CMD} align="end" shrinkable>
              <span
                className="truncate font-mono text-[11.5px] font-medium select-text"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {SCOOP_PREVIEW_CMD}
              </span>
            </Tooltip>
            <Tooltip
              content={
                copiedPkgKey === "scoop" ? t("common.copied") : t("common.copy")
              }
              align="end"
            >
              <button
                type="button"
                aria-label={t("common.copy")}
                onClick={() => handleCopyPkgCmd("scoop", SCOOP_FULL_CMD)}
                className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                style={{
                  color:
                    copiedPkgKey === "scoop" ? "#047857" : SETTINGS_THEME.muted,
                }}
              >
                {copiedPkgKey === "scoop" ? (
                  <Check className="h-3.5 w-3.5" />
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
              </button>
            </Tooltip>
          </div>
        </div>
      </section>

      <FeedbackModal
        open={feedbackOpen}
        onClose={() => setFeedbackOpen(false)}
      />
    </div>
  );
}
