import { CheckCircle2, ExternalLink, FileText, Info } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { settingsBridge } from "../../lib/bridge";
import { getErrorMessage } from "../../lib/formatters";
import { useI18n } from "../../lib/i18n";
import {
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS as BASE_PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS as BASE_SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  WARM_THEME as THEME,
} from "../../lib/uiTheme";
import type { MarkdownFileAssocStatus } from "../../types/settings";

const PRIMARY_BUTTON_CLASS = `${BASE_PRIMARY_BUTTON_CLASS} whitespace-nowrap shrink-0`;

const SECONDARY_BUTTON_CLASS = `${BASE_SECONDARY_BUTTON_CLASS} whitespace-nowrap shrink-0`;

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
          error: getErrorMessage(err),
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
      <div className={GROUP_TITLE_CLASS}>
        {t("settings.general.fileAssocGroup")}
      </div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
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
