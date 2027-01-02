import {
  AlertCircle,
  CheckCircle2,
  Download,
  Loader2,
  Sparkles,
  Store,
} from "lucide-react";
import { updaterBridge } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import type { UpdateStatusPayload } from "../../types/updater";
import {
  formatMegabytes,
  PRIMARY_BUTTON_CLASS,
  RECOVERY_THEME,
  SCROLLABLE_CLASS,
  SECONDARY_BUTTON_CLASS,
} from "./recoveryStyles";

interface RecoveryUpdateCardProps {
  isMsix: boolean;
  updateStatus: UpdateStatusPayload;
  shouldAutoHeal: boolean;
  countdown: number;
  busyAction: string | null;
  onRunUpdateCheck: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
  onCancelAutoUpdate: () => void;
}

export function RecoveryUpdateCard({
  isMsix,
  updateStatus,
  shouldAutoHeal,
  countdown,
  busyAction,
  onRunUpdateCheck,
  onInstallUpdate,
  onCancelAutoUpdate,
}: RecoveryUpdateCardProps) {
  const { t } = useI18n();

  if (isMsix || updateStatus.status === "storeManaged") {
    return (
      <section
        className="rounded-xl border p-3"
        style={{
          backgroundColor: RECOVERY_THEME.surface,
          borderColor: RECOVERY_THEME.border,
        }}
      >
        <div className="flex items-start gap-2.5">
          <div
            className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: "rgba(232, 132, 78, 0.14)" }}
          >
            <Store
              className="h-4 w-4"
              style={{ color: RECOVERY_THEME.accent }}
            />
          </div>
          <div className="min-w-0 flex-1 space-y-1.5">
            <div className="text-xs font-semibold">
              {t("recovery.update.msixTitle")}
            </div>
            <p
              className="text-[11px] leading-relaxed"
              style={{ color: RECOVERY_THEME.muted }}
            >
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
            backgroundColor: RECOVERY_THEME.surface,
            borderColor: RECOVERY_THEME.border,
            color: RECOVERY_THEME.muted,
          }}
        >
          <Loader2
            className="h-3.5 w-3.5 shrink-0 animate-spin"
            style={{ color: RECOVERY_THEME.accent }}
          />
          <span>{t("recovery.update.checking")}</span>
        </section>
      );

    case "upToDate":
      return (
        <section
          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
          style={{
            backgroundColor: RECOVERY_THEME.surface,
            borderColor: RECOVERY_THEME.border,
            color: RECOVERY_THEME.muted,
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
            onClick={() => void onRunUpdateCheck()}
            className="shrink-0 text-[11px] font-medium underline-offset-2 hover:underline"
            style={{ color: RECOVERY_THEME.accent }}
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
            backgroundColor: RECOVERY_THEME.surface,
            borderColor: RECOVERY_THEME.border,
            color: RECOVERY_THEME.muted,
          }}
        >
          <div className="flex min-w-0 items-center gap-2">
            <AlertCircle
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: RECOVERY_THEME.accent }}
            />
            <span className="truncate">
              {t("recovery.update.error", { message: updateStatus.message })}
            </span>
          </div>
          <button
            type="button"
            onClick={() =>
              void (updateStatus.canRetryDownload
                ? onInstallUpdate()
                : onRunUpdateCheck())
            }
            className="shrink-0 text-[11px] font-medium underline-offset-2 hover:underline"
            style={{ color: RECOVERY_THEME.accent }}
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
              : RECOVERY_THEME.surface,
            borderColor: shouldAutoHeal
              ? "rgba(232, 132, 78, 0.55)"
              : RECOVERY_THEME.border,
          }}
        >
          <div className="flex items-start gap-2.5">
            <div
              className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
              style={{ backgroundColor: "rgba(232, 132, 78, 0.18)" }}
            >
              <Sparkles
                className="h-4 w-4"
                style={{ color: RECOVERY_THEME.accent }}
              />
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
                    color: RECOVERY_THEME.accent,
                  }}
                >
                  v{updateStatus.currentVersion} → v{updateStatus.version}
                </span>
              </div>

              <p
                className="text-[11px] leading-relaxed"
                style={{ color: RECOVERY_THEME.muted }}
              >
                {shouldAutoHeal
                  ? t("recovery.update.autoCountdown", { seconds: countdown })
                  : t("recovery.update.availableDesc")}
              </p>

              {updateStatus.body && updateStatus.body.trim().length > 0 && (
                <div
                  className={`max-h-14 whitespace-pre-wrap rounded-md border px-2 py-1 text-[11px] leading-snug ${SCROLLABLE_CLASS}`}
                  style={{
                    backgroundColor: "rgba(255, 255, 255, 0.45)",
                    borderColor: RECOVERY_THEME.border,
                    color: RECOVERY_THEME.muted,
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
                    onCancelAutoUpdate();
                    void onInstallUpdate();
                  }}
                >
                  <Download className="h-3.5 w-3.5" />
                  {t("recovery.update.installNow")}
                </button>
                {shouldAutoHeal && (
                  <button
                    type="button"
                    className={SECONDARY_BUTTON_CLASS}
                    onClick={onCancelAutoUpdate}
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
                style={{ color: RECOVERY_THEME.accent }}
              />
              {t("recovery.update.downloading", {
                version: updateStatus.version,
              })}
            </span>
            {percent !== null && (
              <span
                className="tabular-nums"
                style={{ color: RECOVERY_THEME.accent }}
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
            style={{ backgroundColor: RECOVERY_THEME.border }}
          >
            {percent !== null ? (
              <div
                className="h-full rounded-full transition-[width] duration-300 ease-out"
                style={{
                  width: `${percent}%`,
                  backgroundColor: RECOVERY_THEME.accent,
                }}
              />
            ) : (
              <div
                className="h-full w-1/3 rounded-full"
                style={{
                  backgroundColor: RECOVERY_THEME.accent,
                  animation:
                    "daynote-recovery-indeterminate 1.4s ease-in-out infinite",
                }}
              />
            )}
          </div>
          <p
            className="text-[11px] tabular-nums"
            style={{ color: RECOVERY_THEME.muted }}
          >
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
                style={{ color: RECOVERY_THEME.muted }}
              >
                {t("recovery.update.readyDesc")}
              </p>
              <div className="flex items-center gap-2 pt-0.5">
                <button
                  type="button"
                  className={PRIMARY_BUTTON_CLASS}
                  disabled={busyAction !== null}
                  onClick={() => void onInstallUpdate()}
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
            style={{ color: RECOVERY_THEME.accent }}
          />
          <span>{t("recovery.update.installing")}</span>
        </section>
      );
  }
}
