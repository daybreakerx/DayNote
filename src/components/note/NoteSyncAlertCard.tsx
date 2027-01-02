import { AlertCircle, X } from "lucide-react";
import { useI18n } from "../../lib/i18n";
import type { StickySyncAlert } from "../../lib/syncAlert";
import type { NoteTheme } from "../../types/note";
import { Tooltip } from "../ui/Tooltip";

export interface NoteSyncAlertCardProps {
  alert: StickySyncAlert;
  theme: NoteTheme;
  onPrimaryAction: (action: StickySyncAlert["primaryAction"]) => void;
  onDismiss: (alertKey: string) => void;
  descriptionClamp?: 2 | 3;
  className?: string;
}

export function NoteSyncAlertCard({
  alert,
  theme,
  onPrimaryAction,
  onDismiss,
  descriptionClamp = 3,
  className,
}: NoteSyncAlertCardProps) {
  const { t } = useI18n();
  const hoverBg = theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8";
  const clampClass = descriptionClamp === 2 ? "line-clamp-2" : "line-clamp-3";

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
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#EF4444]" />
          <div className="min-w-0">
            <div className="text-[12px] font-semibold leading-tight">
              {alert.title}
            </div>
            <p
              className={`mt-1 ${clampClass} text-[11px] leading-snug`}
              style={{ color: theme.muted }}
            >
              {alert.description}
            </p>
          </div>
        </div>
        <Tooltip content={t("note.syncAlert.dismiss")} align="end">
          <button
            type="button"
            aria-label={t("note.syncAlert.dismiss")}
            onClick={() => onDismiss(alert.alertKey)}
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
          onClick={() => onPrimaryAction(alert.primaryAction)}
          className="inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
        >
          {alert.primaryActionLabel}
        </button>
        <button
          type="button"
          onClick={() => onDismiss(alert.alertKey)}
          className={`inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md px-2 text-[11px] font-medium transition ${hoverBg}`}
          style={{ color: theme.muted }}
        >
          {t("note.syncAlert.dismiss")}
        </button>
      </div>
    </div>
  );
}
