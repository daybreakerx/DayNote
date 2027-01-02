import { ExternalLink, ShieldCheck } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { noteBridge, settingsBridge } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import type { SettingsSnapshot } from "../../types/settings";
import {
  getErrorMessage,
  GROUP_TITLE_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
  SettingsSwitch,
} from "./settingsUi";

const PRIVACY_POLICY_URL =
  "https://github.com/daybreakerx/DayNote/blob/main/PRIVACY.md";

interface PrivacySettingsSectionProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
}

export function PrivacySettingsSection({
  settings,
  onSettingsChange,
}: PrivacySettingsSectionProps) {
  const { t } = useI18n();
  const mountedRef = useRef(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const enabled = settings.telemetryEnabled ?? true;

  const handleToggle = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await settingsBridge.setTelemetryEnabled(!enabled);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (err) {
      if (!mountedRef.current) return;
      setError(getErrorMessage(err));
    } finally {
      if (mountedRef.current) setBusy(false);
    }
  };

  const handleOpenPrivacyPolicy = () => {
    void noteBridge.openExternalUrl(PRIVACY_POLICY_URL).catch(() => {});
  };

  return (
    <>
      <div className={GROUP_TITLE_CLASS}>{t("settings.general.privacyGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="p-3.5">
          <div className="flex items-center justify-between gap-3.5">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5 text-[13px] font-semibold">
                <ShieldCheck
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: SETTINGS_THEME.accent }}
                />
                <span>{t("settings.general.telemetryTitle")}</span>
              </div>
              <p
                className="mt-0.5 text-[11.5px] leading-relaxed"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {t("settings.general.telemetryDesc")}
              </p>
            </div>
            <SettingsSwitch
              checked={enabled}
              ariaLabel={t("settings.general.telemetryTitle")}
              disabled={busy}
              onClick={() => void handleToggle()}
            />
          </div>

          <div
            className="mt-2.5 space-y-1.5 rounded-lg border px-2.5 py-2 text-[11px] leading-relaxed"
            style={{
              backgroundColor: "rgba(255, 255, 255, 0.45)",
              borderColor: SETTINGS_THEME.border,
              color: SETTINGS_THEME.muted,
            }}
          >
            <p>
              <span
                className="font-semibold"
                style={{ color: SETTINGS_THEME.text }}
              >
                {t("settings.general.telemetryCollectedLabel")}
              </span>{" "}
              {t("settings.general.telemetryCollectedItems")}
            </p>
            <p>
              <span
                className="font-semibold"
                style={{ color: SETTINGS_THEME.text }}
              >
                {t("settings.general.telemetryNeverCollectedLabel")}
              </span>{" "}
              {t("settings.general.telemetryNeverCollectedItems")}
            </p>
            <div className="pt-0.5">
              <button
                type="button"
                onClick={handleOpenPrivacyPolicy}
                className="inline-flex items-center gap-1 text-[11px] font-medium transition hover:underline"
                style={{ color: SETTINGS_THEME.accent }}
              >
                <span>{t("settings.general.privacyPolicyLink")}</span>
                <ExternalLink className="h-3 w-3 shrink-0" />
              </button>
            </div>
          </div>

          {error && (
            <div
              className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.08)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {error}
            </div>
          )}
        </div>
      </section>
    </>
  );
}
