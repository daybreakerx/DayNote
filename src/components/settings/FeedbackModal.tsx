import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Loader2,
  MessageSquarePlus,
  Send,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { settingsBridge } from "../../lib/bridge";
import { getErrorMessage } from "../../lib/formatters";
import { useI18n } from "../../lib/i18n";
import {
  PRIMARY_BUTTON_CLASS,
  SCROLLABLE_CLASS,
  SECONDARY_BUTTON_CLASS,
  WARM_THEME as THEME,
} from "../../lib/uiTheme";
import type {
  FeedbackCategory,
  FeedbackContextPayload,
} from "../../types/settings";

const MAX_CONTENT_CHARS = 2000;
const MIN_CONTENT_CHARS = 5;

interface FeedbackModalProps {
  open: boolean;
  onClose: () => void;
}

export function FeedbackModal({ open, onClose }: FeedbackModalProps) {
  const { t } = useI18n();
  const [context, setContext] = useState<FeedbackContextPayload | null>(null);
  const [category, setCategory] = useState<FeedbackCategory>("bug");
  const [content, setContent] = useState("");
  const [contact, setContact] = useState("");
  const [includeDiagnostics, setIncludeDiagnostics] = useState(true);
  const [includeCrashLog, setIncludeCrashLog] = useState(false);
  const [showCrashPreview, setShowCrashPreview] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitted, setSubmitted] = useState(false);

  useEffect(() => {
    if (!open) return;
    let active = true;
    setError(null);
    setSubmitted(false);
    setShowCrashPreview(false);
    void settingsBridge
      .getFeedbackContext()
      .then((ctx) => {
        if (!active) return;
        setContext(ctx);
        setContact((prev) => (prev.trim() ? prev : (ctx.defaultContact ?? "")));
        if (!ctx.hasCrashLog) {
          setIncludeCrashLog(false);
        }
      })
      .catch(() => {
        // Non-fatal: user can still type and submit feedback without pre-loaded context.
      });
    return () => {
      active = false;
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (!submitting) onClose();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, submitting, onClose]);

  if (!open) return null;

  const trimmedLen = [...content.trim()].length;
  const canSubmit =
    !submitting &&
    trimmedLen >= MIN_CONTENT_CHARS &&
    trimmedLen <= MAX_CONTENT_CHARS;

  const handleSubmit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setError(null);
    try {
      await settingsBridge.submitFeedback({
        category,
        content: content.trim(),
        contact: contact.trim() || null,
        includeDiagnostics,
        includeCrashLog: includeCrashLog && Boolean(context?.hasCrashLog),
      });
      setSubmitted(true);
      setContent("");
      setIncludeCrashLog(false);
    } catch (err) {
      setError(getErrorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  const diagSummary = context
    ? [
        `v${context.appVersion}`,
        context.installChannel,
        context.osVersion,
        context.locale,
        context.receiveBetaUpdates ? "beta" : "stable",
      ].join(" · ")
    : null;

  const categories: Array<{ id: FeedbackCategory; label: string }> = [
    { id: "bug", label: t("feedback.category.bug") },
    { id: "feature", label: t("feedback.category.feature") },
    { id: "other", label: t("feedback.category.other") },
  ];

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="daynote-feedback-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[#23201A]/45 p-4 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !submitting) {
          onClose();
        }
      }}
    >
      <div
        className="dn-popover-in flex max-h-[90vh] w-full max-w-[440px] flex-col overflow-hidden rounded-2xl border shadow-2xl"
        style={{
          backgroundColor: THEME.background,
          borderColor: THEME.borderStrong,
          color: THEME.text,
        }}
      >
        <div
          className="flex shrink-0 items-center justify-between border-b px-4 py-3"
          style={{
            backgroundColor: THEME.sidebar,
            borderColor: THEME.border,
          }}
        >
          <div className="flex items-center gap-2">
            <MessageSquarePlus
              className="h-4 w-4 shrink-0"
              style={{ color: THEME.accent }}
            />
            <h3
              id="daynote-feedback-modal-title"
              className="text-[14px] font-semibold tracking-tight"
            >
              {t("feedback.title")}
            </h3>
          </div>
          <button
            type="button"
            aria-label={t("common.close")}
            disabled={submitting}
            onClick={onClose}
            className="flex h-7 w-7 items-center justify-center rounded-lg transition hover:bg-black/8 disabled:opacity-45"
            style={{ color: THEME.muted }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {submitted ? (
          <div className="flex flex-col items-center gap-3 px-5 py-8 text-center">
            <div
              className="flex h-11 w-11 items-center justify-center rounded-full"
              style={{ backgroundColor: "rgba(47, 111, 78, 0.13)" }}
            >
              <CheckCircle2 className="h-6 w-6 text-[#2F6F4E]" />
            </div>
            <div className="space-y-1">
              <p className="text-[14px] font-semibold">
                {t("feedback.successTitle")}
              </p>
              <p
                className="text-[12px] leading-relaxed"
                style={{ color: THEME.muted }}
              >
                {t("feedback.successDesc")}
              </p>
            </div>
            <button
              type="button"
              onClick={onClose}
              className={`${PRIMARY_BUTTON_CLASS} mt-2 h-8 px-5`}
            >
              {t("common.close")}
            </button>
          </div>
        ) : (
          <>
            <div className={`min-h-0 flex-1 space-y-3.5 px-4 py-3.5 ${SCROLLABLE_CLASS}`}>
              {/* Category pills */}
              <div>
                <div className="mb-1.5 text-[11.5px] font-semibold">
                  {t("feedback.categoryLabel")}
                </div>
                <div className="flex items-center gap-1.5">
                  {categories.map((item) => {
                    const active = category === item.id;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        disabled={submitting}
                        onClick={() => setCategory(item.id)}
                        className={`h-7 rounded-lg border px-3 text-[11.5px] font-medium transition ${
                          active
                            ? "border-[#E8844E] bg-[#E8844E] text-white shadow-xs"
                            : "border-[#E7DDB0] bg-white/60 text-[#574C34] hover:bg-white/90"
                        }`}
                      >
                        {item.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Description textarea */}
              <div>
                <div className="mb-1 flex items-center justify-between">
                  <label
                    htmlFor="daynote-feedback-content"
                    className="text-[11.5px] font-semibold"
                  >
                    {t("feedback.contentLabel")}
                  </label>
                  <span
                    className="text-[10.5px] tabular-nums"
                    style={{
                      color:
                        trimmedLen > MAX_CONTENT_CHARS
                          ? "#B91C1C"
                          : THEME.faint,
                    }}
                  >
                    {trimmedLen} / {MAX_CONTENT_CHARS}
                  </span>
                </div>
                <textarea
                  id="daynote-feedback-content"
                  rows={4}
                  maxLength={MAX_CONTENT_CHARS}
                  disabled={submitting}
                  value={content}
                  onChange={(e) => {
                    setContent(e.target.value);
                    if (error) setError(null);
                  }}
                  placeholder={t("feedback.contentPlaceholder")}
                  className="w-full resize-none rounded-xl border border-[#E7DDB0] bg-white/75 px-3 py-2 text-[12px] leading-relaxed text-[#23201A] outline-none placeholder:text-[#A79E80] focus:border-[#E8844E] focus:bg-white"
                />
              </div>

              {/* Optional contact */}
              <div>
                <label
                  htmlFor="daynote-feedback-contact"
                  className="mb-1 block text-[11.5px] font-semibold"
                >
                  {t("feedback.contactLabel")}
                </label>
                <input
                  id="daynote-feedback-contact"
                  type="text"
                  maxLength={160}
                  disabled={submitting}
                  value={contact}
                  onChange={(e) => setContact(e.target.value)}
                  placeholder={t("feedback.contactPlaceholder")}
                  className="h-8 w-full rounded-xl border border-[#E7DDB0] bg-white/75 px-3 text-[12px] text-[#23201A] outline-none placeholder:text-[#A79E80] focus:border-[#E8844E] focus:bg-white"
                />
              </div>

              {/* Diagnostic checkboxes */}
              <div
                className="space-y-2 rounded-xl border p-2.5"
                style={{
                  backgroundColor: "rgba(255, 255, 255, 0.50)",
                  borderColor: THEME.border,
                }}
              >
                <label className="flex cursor-pointer items-start gap-2">
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={includeDiagnostics}
                    disabled={submitting}
                    onClick={() => setIncludeDiagnostics((v) => !v)}
                    className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition"
                    style={{
                      backgroundColor: includeDiagnostics
                        ? THEME.accent
                        : "#FFFDF5",
                      borderColor: includeDiagnostics
                        ? THEME.accent
                        : THEME.borderStrong,
                      color: "#FFFFFF",
                    }}
                  >
                    {includeDiagnostics && (
                      <Check className="h-3 w-3 stroke-[2.6]" />
                    )}
                  </button>
                  <div className="min-w-0 flex-1">
                    <div className="text-[11.5px] font-medium">
                      {t("feedback.includeDiagnostics")}
                    </div>
                    {diagSummary && (
                      <div
                        className="mt-0.5 font-mono text-[10px]"
                        style={{ color: THEME.muted }}
                      >
                        {diagSummary}
                      </div>
                    )}
                  </div>
                </label>

                <div
                  className="border-t pt-2"
                  style={{ borderColor: THEME.border }}
                >
                  <div className="flex items-start justify-between gap-2">
                    <label
                      className={`flex items-start gap-2 ${
                        context?.hasCrashLog
                          ? "cursor-pointer"
                          : "cursor-not-allowed opacity-60"
                      }`}
                    >
                      <button
                        type="button"
                        role="checkbox"
                        aria-checked={
                          includeCrashLog && Boolean(context?.hasCrashLog)
                        }
                        disabled={submitting || !context?.hasCrashLog}
                        onClick={() => setIncludeCrashLog((v) => !v)}
                        className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition"
                        style={{
                          backgroundColor:
                            includeCrashLog && context?.hasCrashLog
                              ? THEME.accent
                              : "#FFFDF5",
                          borderColor:
                            includeCrashLog && context?.hasCrashLog
                              ? THEME.accent
                              : THEME.borderStrong,
                          color: "#FFFFFF",
                        }}
                      >
                        {includeCrashLog && context?.hasCrashLog && (
                          <Check className="h-3 w-3 stroke-[2.6]" />
                        )}
                      </button>
                      <div className="min-w-0 flex-1">
                        <div className="text-[11.5px] font-medium">
                          {t("feedback.includeCrashLog")}
                        </div>
                        <div
                          className="mt-0.5 text-[10.5px]"
                          style={{ color: THEME.muted }}
                        >
                          {context?.hasCrashLog
                            ? t("feedback.crashLogAvailableHint")
                            : t("feedback.crashLogEmptyHint")}
                        </div>
                      </div>
                    </label>
                    {context?.hasCrashLog && context.crashLogExcerpt && (
                      <button
                        type="button"
                        onClick={() => setShowCrashPreview((v) => !v)}
                        className="inline-flex shrink-0 items-center gap-0.5 text-[10.5px] font-medium transition hover:underline"
                        style={{ color: THEME.accent }}
                      >
                        <span>
                          {showCrashPreview
                            ? t("feedback.hideCrashPreview")
                            : t("feedback.previewCrashLog")}
                        </span>
                        {showCrashPreview ? (
                          <ChevronUp className="h-3 w-3" />
                        ) : (
                          <ChevronDown className="h-3 w-3" />
                        )}
                      </button>
                    )}
                  </div>

                  {showCrashPreview && context?.crashLogExcerpt && (
                    <pre
                      className={`mt-2 max-h-28 overflow-auto whitespace-pre-wrap break-all rounded-lg border p-2 font-mono text-[10px] leading-snug ${SCROLLABLE_CLASS}`}
                      style={{
                        backgroundColor: "rgba(255, 253, 242, 0.9)",
                        borderColor: THEME.border,
                        color: THEME.muted,
                      }}
                    >
                      {context.crashLogExcerpt}
                    </pre>
                  )}
                </div>

                <p className="text-[10.5px]" style={{ color: THEME.faint }}>
                  {t("feedback.privacyNote")}
                </p>
              </div>

              {error && (
                <div
                  role="alert"
                  className="flex items-start gap-1.5 rounded-lg border px-2.5 py-2 text-[11px] font-medium"
                  style={{
                    backgroundColor: "rgba(220, 38, 38, 0.07)",
                    borderColor: "rgba(220, 38, 38, 0.25)",
                    color: "#B91C1C",
                  }}
                >
                  <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  <span>{error}</span>
                </div>
              )}
            </div>

            <div
              className="flex shrink-0 items-center justify-end gap-2 border-t px-4 py-3"
              style={{
                backgroundColor: THEME.sidebar,
                borderColor: THEME.border,
              }}
            >
              <button
                type="button"
                disabled={submitting}
                onClick={onClose}
                className={SECONDARY_BUTTON_CLASS}
              >
                {t("common.cancel")}
              </button>
              <button
                type="button"
                disabled={!canSubmit}
                onClick={() => void handleSubmit()}
                className={`${PRIMARY_BUTTON_CLASS} h-7 px-3.5`}
              >
                {submitting ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Send className="h-3.5 w-3.5" />
                )}
                <span>
                  {submitting
                    ? t("feedback.submitting")
                    : t("feedback.submitBtn")}
                </span>
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
