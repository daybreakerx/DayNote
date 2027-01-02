import { Sparkles, X } from "lucide-react";
import { useEffect } from "react";
import { telemetryBridge } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import type { NoteTheme } from "../../types/note";
import { Tooltip } from "../ui/Tooltip";

export interface NoteWelcomeGuideCardProps {
  theme: NoteTheme;
  onLogin: () => void;
  onDismiss: () => void;
  className?: string;
}

export function NoteWelcomeGuideCard({
  theme,
  onLogin,
  onDismiss,
  className,
}: NoteWelcomeGuideCardProps) {
  const { t } = useI18n();
  const hoverBg = theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8";

  useEffect(() => {
    void telemetryBridge.recordCloudOnboardingShown("note_welcome_card");
  }, []);

  return (
    <div
      className={
        className
          ? `flex flex-col justify-between ${className}`
          : "flex flex-col justify-between"
      }
    >
      <div className="flex items-start justify-between gap-2">
        <div className="flex min-w-0 items-start gap-1.5">
          <Sparkles className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#E8844E]" />
          <div className="min-w-0">
            <div className="text-[12px] font-semibold leading-tight">
              {t("note.welcomeGuide.title")}
            </div>
            <p
              className="mt-1 line-clamp-3 text-[11px] leading-snug"
              style={{ color: theme.muted }}
            >
              {t("note.welcomeGuide.desc")}
            </p>
          </div>
        </div>
        <Tooltip content={t("note.welcomeGuide.dismiss")} align="end">
          <button
            type="button"
            aria-label={t("note.welcomeGuide.dismiss")}
            onClick={onDismiss}
            className={`grid h-5 w-5 shrink-0 place-items-center rounded-md transition ${hoverBg}`}
            style={{ color: theme.muted }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </Tooltip>
      </div>
      <div className="mt-2 flex flex-wrap items-center justify-between gap-2 pt-0.5">
        <button
          type="button"
          onClick={onLogin}
          className="inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
        >
          {t("note.welcomeGuide.action")}
        </button>
        <button
          type="button"
          onClick={onDismiss}
          className={`inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md px-2 text-[11px] font-medium transition ${hoverBg}`}
          style={{ color: theme.muted }}
        >
          {t("note.welcomeGuide.dismiss")}
        </button>
      </div>
    </div>
  );
}
