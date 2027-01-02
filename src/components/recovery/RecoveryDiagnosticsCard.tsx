import { Check, ChevronDown, ChevronRight, Copy } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "../../lib/i18n";
import { RECOVERY_THEME, SCROLLABLE_CLASS } from "./recoveryStyles";

interface RecoverySummaryCardProps {
  reasonHeadline: string;
}

export function RecoverySummaryCard({
  reasonHeadline,
}: RecoverySummaryCardProps) {
  const { t } = useI18n();

  return (
    <section
      className="rounded-xl border p-3"
      style={{
        backgroundColor: RECOVERY_THEME.surface,
        borderColor: RECOVERY_THEME.border,
      }}
    >
      <h1 className="text-[13px] font-semibold leading-snug">
        {reasonHeadline}
      </h1>
      <p
        className="mt-1 text-[11px] leading-relaxed"
        style={{ color: RECOVERY_THEME.muted }}
      >
        {t("recovery.notesSafeHint")}
      </p>
    </section>
  );
}

interface RecoveryCrashLogCardProps {
  excerpt: string;
}

export function RecoveryCrashLogCard({ excerpt }: RecoveryCrashLogCardProps) {
  const { t } = useI18n();
  const [logExpanded, setLogExpanded] = useState(false);
  const [logCopied, setLogCopied] = useState(false);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const handleCopyExcerpt = useCallback(async () => {
    if (!excerpt) return;
    try {
      await navigator.clipboard.writeText(excerpt);
      setLogCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setLogCopied(false);
      }, 1500);
    } catch {
      // Clipboard may be unavailable in some environments
    }
  }, [excerpt]);

  return (
    <section
      className="rounded-xl border"
      style={{
        backgroundColor: RECOVERY_THEME.surface,
        borderColor: RECOVERY_THEME.border,
      }}
    >
      <div className="flex items-center justify-between px-3 py-2">
        <button
          type="button"
          onClick={() => setLogExpanded((prev) => !prev)}
          className="flex min-w-0 flex-1 items-center gap-1.5 text-left text-xs font-medium"
          style={{ color: RECOVERY_THEME.text }}
        >
          {logExpanded ? (
            <ChevronDown
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: RECOVERY_THEME.muted }}
            />
          ) : (
            <ChevronRight
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: RECOVERY_THEME.muted }}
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
            style={{ color: RECOVERY_THEME.muted }}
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
            borderColor: RECOVERY_THEME.border,
            color: RECOVERY_THEME.muted,
          }}
        >
          {excerpt}
        </pre>
      )}
    </section>
  );
}
