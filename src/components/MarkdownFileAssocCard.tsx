import { CheckCircle2, ExternalLink, FileText, Info } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { settingsBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
import type { MarkdownFileAssocStatus } from "../types/settings";

const THEME = {
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
} as const;

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60 whitespace-nowrap shrink-0";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50 whitespace-nowrap shrink-0";

export function MarkdownFileAssocCard() {
  const { t } = useI18n();
  const [status, setStatus] = useState<MarkdownFileAssocStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{
    type: "success" | "error";
    message: string;
  } | null>(null);

  const refreshStatus = useCallback(async () => {
    try {
      const next = await settingsBridge.getMarkdownFileAssocStatus();
      setStatus(next);
    } catch {
      // ignore query failure
    }
  }, []);

  useEffect(() => {
    void refreshStatus();
    const onFocus = () => {
      void refreshStatus();
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refreshStatus]);

  if (status && !status.supported) {
    return null;
  }

  const handleAction = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      if (status?.isDefault) {
        await settingsBridge.openSystemDefaultAppsSettings();
      } else {
        const res = await settingsBridge.setDefaultMarkdownHandler();
        setStatus(res.status);
        if (!res.openedSystemSettings && res.status.isDefault) {
          setFeedback({
            type: "success",
            message: t("settings.general.fileAssocDirectDone"),
          });
        }
      }
    } catch (err) {
      setFeedback({
        type: "error",
        message: t("settings.general.fileAssocFailed", {
          error: err instanceof Error ? err.message : String(err),
        }),
      });
    } finally {
      setBusy(false);
    }
  };

  const isDefault = status?.isDefault ?? false;
  const canSetDirectly = status?.canSetDirectly ?? false;
  const deepLinkSupported = status?.deepLinkSupported ?? false;

  const hintText = isDefault
    ? t("settings.general.fileAssocHintDefault")
    : canSetDirectly
      ? t("settings.general.fileAssocHintDirect")
      : deepLinkSupported
        ? t("settings.general.fileAssocHintDeepLink")
        : t("settings.general.fileAssocHint");

  return (
    <>
      <div className="mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5">
        {t("settings.general.fileAssocGroup")}
      </div>
      <section
        className="overflow-hidden rounded-xl border"
        style={{
          backgroundColor: "rgba(255, 255, 255, 0.44)",
          borderColor: THEME.border,
        }}
      >
        <div className="flex flex-col gap-2.5 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-[13px] font-semibold">
                  {t("settings.general.fileAssocTitle")}
                </span>
                {status && isDefault && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#059669]/12 px-2 py-0.5 text-[10.5px] font-semibold text-[#047857]">
                    <CheckCircle2 className="h-3 w-3" />
                    {t("settings.general.fileAssocBadgeDefault")}
                  </span>
                )}
                {status && !isDefault && status.currentHandler && (
                  <span className="inline-flex max-w-[180px] items-center truncate rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-medium text-[#7A725A]">
                    {t("settings.general.fileAssocBadgeOther", {
                      app: status.currentHandler,
                    })}
                  </span>
                )}
              </div>
            </div>
            <button
              type="button"
              disabled={busy}
              className={isDefault ? SECONDARY_BUTTON_CLASS : PRIMARY_BUTTON_CLASS}
              onClick={() => void handleAction()}
            >
              {isDefault ? (
                <>
                  <ExternalLink className="h-3.5 w-3.5" />
                  {t("settings.general.fileAssocOpenDefaultApps")}
                </>
              ) : canSetDirectly ? (
                <>
                  <FileText className="h-3.5 w-3.5" />
                  {t("settings.general.fileAssocSetDirectly")}
                </>
              ) : (
                <>
                  <ExternalLink className="h-3.5 w-3.5" />
                  {t("settings.general.fileAssocSetDefault")}
                </>
              )}
            </button>
          </div>

          <p
            className="text-[11.5px] leading-relaxed"
            style={{ color: THEME.muted }}
          >
            {t("settings.general.fileAssocDesc")}
          </p>

          <div className="h-px" style={{ backgroundColor: THEME.border }} />

          <div
            className="flex items-start gap-1.5 text-[11px] leading-relaxed"
            style={{ color: THEME.muted }}
          >
            <Info className="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>{hintText}</span>
          </div>

          {feedback && (
            <div
              className="rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
              style={
                feedback.type === "success"
                  ? {
                      backgroundColor: "rgba(5, 150, 105, 0.10)",
                      borderColor: "rgba(5, 150, 105, 0.28)",
                      color: "#047857",
                    }
                  : {
                      backgroundColor: "rgba(220, 38, 38, 0.08)",
                      borderColor: "rgba(220, 38, 38, 0.25)",
                      color: "#B91C1C",
                    }
              }
            >
              {feedback.message}
            </div>
          )}
        </div>
      </section>
    </>
  );
}
