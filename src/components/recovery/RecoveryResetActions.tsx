import {
  AlertCircle,
  CheckCircle2,
  FileText,
  FolderOpen,
  LayoutGrid,
  Loader2,
  RotateCcw,
} from "lucide-react";
import { useI18n } from "../../lib/i18n";
import {
  type ActionFeedback,
  PRIMARY_BUTTON_CLASS,
  RECOVERY_THEME,
  SECONDARY_BUTTON_CLASS,
} from "./recoveryStyles";

interface RecoveryResetActionsProps {
  isUpdateLocked: boolean;
  busyAction: string | null;
  confirmReset: "layout" | "settings" | null;
  feedback: ActionFeedback | null;
  onOpenNotesDir: () => Promise<void>;
  onOpenLogsDir: () => Promise<void>;
  onToggleConfirmReset: (target: "layout" | "settings") => void;
  onCancelConfirmReset: () => void;
  onConfirmReset: () => Promise<void>;
}

export function RecoveryResetActions({
  isUpdateLocked,
  busyAction,
  confirmReset,
  feedback,
  onOpenNotesDir,
  onOpenLogsDir,
  onToggleConfirmReset,
  onCancelConfirmReset,
  onConfirmReset,
}: RecoveryResetActionsProps) {
  const { t } = useI18n();

  return (
    <section className="space-y-2">
      <h2
        className="px-0.5 text-[11px] font-semibold uppercase tracking-wide"
        style={{ color: RECOVERY_THEME.muted }}
      >
        {t("recovery.actions.title")}
      </h2>
      <div className="grid grid-cols-2 gap-2">
        <button
          type="button"
          disabled={isUpdateLocked}
          onClick={() => void onOpenNotesDir()}
          className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
          style={{
            backgroundColor: RECOVERY_THEME.surface,
            borderColor: RECOVERY_THEME.border,
          }}
        >
          <FolderOpen
            className="mt-0.5 h-4 w-4 shrink-0"
            style={{ color: RECOVERY_THEME.accent }}
          />
          <div className="min-w-0">
            <div className="text-xs font-semibold leading-tight">
              {t("recovery.actions.openNotes")}
            </div>
            <div
              className="mt-0.5 text-[11px] leading-snug"
              style={{ color: RECOVERY_THEME.muted }}
            >
              {t("recovery.actions.openNotesDesc")}
            </div>
          </div>
        </button>

        <button
          type="button"
          disabled={isUpdateLocked}
          onClick={() => void onOpenLogsDir()}
          className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
          style={{
            backgroundColor: RECOVERY_THEME.surface,
            borderColor: RECOVERY_THEME.border,
          }}
        >
          <FileText
            className="mt-0.5 h-4 w-4 shrink-0"
            style={{ color: RECOVERY_THEME.accent }}
          />
          <div className="min-w-0">
            <div className="text-xs font-semibold leading-tight">
              {t("recovery.actions.openLogs")}
            </div>
            <div
              className="mt-0.5 text-[11px] leading-snug"
              style={{ color: RECOVERY_THEME.muted }}
            >
              {t("recovery.actions.openLogsDesc")}
            </div>
          </div>
        </button>

        <button
          type="button"
          disabled={isUpdateLocked || busyAction !== null}
          onClick={() => onToggleConfirmReset("layout")}
          className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
          style={{
            backgroundColor:
              confirmReset === "layout"
                ? "rgba(232, 132, 78, 0.12)"
                : RECOVERY_THEME.surface,
            borderColor:
              confirmReset === "layout"
                ? "rgba(232, 132, 78, 0.55)"
                : RECOVERY_THEME.border,
          }}
        >
          <LayoutGrid
            className="mt-0.5 h-4 w-4 shrink-0"
            style={{ color: RECOVERY_THEME.accent }}
          />
          <div className="min-w-0">
            <div className="text-xs font-semibold leading-tight">
              {t("recovery.actions.resetLayout")}
            </div>
            <div
              className="mt-0.5 text-[11px] leading-snug"
              style={{ color: RECOVERY_THEME.muted }}
            >
              {t("recovery.actions.resetLayoutDesc")}
            </div>
          </div>
        </button>

        <button
          type="button"
          disabled={isUpdateLocked || busyAction !== null}
          onClick={() => onToggleConfirmReset("settings")}
          className="flex items-start gap-2.5 rounded-xl border p-2.5 text-left transition enabled:hover:bg-white/70 active:scale-[0.99] disabled:cursor-not-allowed disabled:opacity-55"
          style={{
            backgroundColor:
              confirmReset === "settings"
                ? "rgba(232, 132, 78, 0.12)"
                : RECOVERY_THEME.surface,
            borderColor:
              confirmReset === "settings"
                ? "rgba(232, 132, 78, 0.55)"
                : RECOVERY_THEME.border,
          }}
        >
          <RotateCcw
            className="mt-0.5 h-4 w-4 shrink-0"
            style={{ color: RECOVERY_THEME.accent }}
          />
          <div className="min-w-0">
            <div className="text-xs font-semibold leading-tight">
              {t("recovery.actions.resetSettings")}
            </div>
            <div
              className="mt-0.5 text-[11px] leading-snug"
              style={{ color: RECOVERY_THEME.muted }}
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
          <p
            className="text-[11px] leading-relaxed"
            style={{ color: RECOVERY_THEME.text }}
          >
            {confirmReset === "layout"
              ? t("recovery.actions.resetLayoutConfirm")
              : t("recovery.actions.resetSettingsConfirm")}
          </p>
          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={busyAction !== null}
              onClick={onCancelConfirmReset}
            >
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className={PRIMARY_BUTTON_CLASS}
              disabled={busyAction !== null}
              onClick={() => void onConfirmReset()}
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
  );
}
