import { RotateCcw } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "../../lib/i18n";
import type { SettingsSnapshot } from "../../types/settings";
import { Tooltip } from "../Tooltip";

export const SETTINGS_THEME = {
  background: "#FCF6CE",
  sidebar: "#F5EDC0",
  border: "#E7DDB0",
  borderStrong: "#DCCF9C",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

export const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

export const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50";

export const GHOST_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg px-2.5 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-45";

export const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

export const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";
export const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: SETTINGS_THEME.border,
} as const;

export function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

export function useDebouncedNumberSetting(
  committedValue: number | undefined,
  defaultValue: number,
  commitFn: (nextValue: number) => Promise<SettingsSnapshot>,
  onSettingsChange: (next: SettingsSnapshot) => void
) {
  const [draft, setDraft] = useState<number>(committedValue ?? defaultValue);
  const [error, setError] = useState<string | null>(null);
  const mountedRef = useRef(true);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const seqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (typeof committedValue === "number" && timerRef.current === null) {
      setDraft(committedValue);
    }
  }, [committedValue]);

  const commit = useCallback(
    async (nextValue: number) => {
      const seq = ++seqRef.current;
      try {
        setError(null);
        const updated = await commitFn(nextValue);
        if (!mountedRef.current || seq !== seqRef.current) return;
        onSettingsChange(updated);
      } catch (err) {
        if (!mountedRef.current || seq !== seqRef.current) return;
        setError(getErrorMessage(err));
      }
    },
    [commitFn, onSettingsChange]
  );

  const handleInput = useCallback(
    (nextValue: number) => {
      setDraft(nextValue);
      if (timerRef.current) {
        clearTimeout(timerRef.current);
      }
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        void commit(nextValue);
      }, 80);
    },
    [commit]
  );

  const handleReset = useCallback(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setDraft(defaultValue);
    void commit(defaultValue);
  }, [commit, defaultValue]);

  return { draft, error, handleInput, handleReset };
}

interface SettingsSwitchProps {
  checked: boolean;
  trackActive?: boolean;
  ariaLabel: string;
  disabled?: boolean;
  onClick: () => void;
}

export function SettingsSwitch({
  checked,
  trackActive = checked,
  ariaLabel,
  disabled = false,
  onClick,
}: SettingsSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={onClick}
      className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
      style={{
        backgroundColor: trackActive
          ? SETTINGS_THEME.accent
          : "rgba(80, 62, 20, 0.16)",
      }}
    >
      <span
        className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
        style={{
          transform: checked ? "translateX(16px)" : "translateX(2px)",
        }}
      />
    </button>
  );
}

interface SettingsSliderRowProps {
  label: string;
  description: string;
  min: number;
  max: number;
  defaultValue: number;
  value: number;
  resetAriaLabel: string;
  error: string | null;
  borderTop?: boolean;
  onChange: (nextValue: number) => void;
  onReset: () => void;
}

export function SettingsSliderRow({
  label,
  description,
  min,
  max,
  defaultValue,
  value,
  resetAriaLabel,
  error,
  borderTop = false,
  onChange,
  onReset,
}: SettingsSliderRowProps) {
  const { t } = useI18n();

  return (
    <>
      <div
        className={`flex items-center justify-between gap-4 ${borderTop ? "border-t " : ""}px-3.5 py-3`}
        style={borderTop ? { borderColor: SETTINGS_THEME.border } : undefined}
      >
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">{label}</div>
          <p
            className="mt-0.5 text-[11.5px] leading-relaxed"
            style={{ color: SETTINGS_THEME.muted }}
          >
            {description}
          </p>
        </div>
        <div className="flex w-[224px] shrink-0 items-center gap-2">
          <input
            type="range"
            aria-label={label}
            min={min}
            max={max}
            step={1}
            value={value}
            onChange={(e) => onChange(Number(e.target.value))}
            className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
          />
          <span
            className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
            style={{
              backgroundColor: "rgba(255, 255, 255, 0.60)",
              borderColor: SETTINGS_THEME.border,
              color: SETTINGS_THEME.text,
            }}
          >
            {value}px
          </span>
          <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
            {value !== defaultValue && (
              <Tooltip content={t("common.resetDefault")}>
                <button
                  type="button"
                  aria-label={resetAriaLabel}
                  onClick={onReset}
                  className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                  style={{ color: SETTINGS_THEME.muted }}
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            )}
          </span>
        </div>
      </div>

      {error && (
        <div
          className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
          style={{
            borderColor: SETTINGS_THEME.border,
            backgroundColor: "rgba(220, 38, 38, 0.06)",
          }}
        >
          {error}
        </div>
      )}
    </>
  );
}
