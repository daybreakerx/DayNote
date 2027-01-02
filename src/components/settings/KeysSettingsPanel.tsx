import { AlertTriangle, BookOpen, RotateCcw, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { cheatsheetBridge, settingsBridge } from "../../lib/bridge";
import { useI18n, type TranslationKey } from "../../lib/i18n";
import { keyboardEventToAccelerator } from "../../lib/shortcutRecorder";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type SettingsSnapshot,
  type ShortcutAction,
  type ShortcutRegistrationStatus,
} from "../../types/settings";
import { Tooltip } from "../ui/Tooltip";
import {
  fireAndForget,
  getErrorMessage,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
} from "./settingsUi";

interface ShortcutRowConfig {
  action: ShortcutAction;
  labelKey: TranslationKey;
  statusKey: keyof ShortcutRegistrationStatus;
}

const SHORTCUT_ROWS: ShortcutRowConfig[] = [
  { action: "newNote", labelKey: "settings.keys.action.newNote", statusKey: "newNoteConflict" },
  { action: "showAll", labelKey: "settings.keys.action.showAll", statusKey: "showAllConflict" },
  { action: "hideAll", labelKey: "settings.keys.action.hideAll", statusKey: "hideAllConflict" },
  {
    action: "cheatSheet",
    labelKey: "settings.keys.action.cheatSheet",
    statusKey: "cheatSheetConflict",
  },
];

function KeycapSequence({
  label,
  compact = false,
}: {
  label: string;
  compact?: boolean;
}) {
  const parts = label
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean);
  if (parts.length === 0) return null;

  return (
    <span className="inline-flex flex-wrap items-center gap-0.5">
      {parts.map((part, index) => (
        <span key={`${part}-${index}`} className="inline-flex items-center gap-0.5">
          {index > 0 && (
            <span className="text-[9.5px]" style={{ color: SETTINGS_THEME.faint }}>
              +
            </span>
          )}
          <kbd
            className={`inline-flex items-center rounded border border-b-2 font-mono font-medium leading-none whitespace-nowrap ${
              compact ? "h-[18px] px-1.5 text-[10px]" : "h-[18px] px-1.5 text-[10px]"
            }`}
            style={{
              backgroundColor: "#FFFDF0",
              borderColor: SETTINGS_THEME.borderStrong,
              color: "#4B4535",
            }}
          >
            {part}
          </kbd>
        </span>
      ))}
    </span>
  );
}

interface KeysSettingsPanelProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
  onRecordingChange: (recording: boolean) => void;
}

export function KeysSettingsPanel({
  settings,
  onSettingsChange,
  onRecordingChange,
}: KeysSettingsPanelProps) {
  const { t } = useI18n();
  const mountedRef = useRef(true);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const recordingActionRef = useRef<ShortcutAction | null>(null);
  const requestTokenRef = useRef(0);
  const appliedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [recordingAction, setRecordingAction] =
    useState<ShortcutAction | null>(null);
  const [shortcutError, setShortcutError] = useState<{
    action: ShortcutAction;
    message: string;
  } | null>(null);
  const [appliedAction, setAppliedAction] = useState<ShortcutAction | null>(
    null
  );

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestTokenRef.current += 1;
      recordingActionRef.current = null;
      if (appliedTimerRef.current) {
        clearTimeout(appliedTimerRef.current);
        appliedTimerRef.current = null;
      }
      onRecordingChange(false);
    };
  }, [onRecordingChange]);

  useEffect(() => {
    onRecordingChange(recordingAction !== null);
  }, [onRecordingChange, recordingAction]);

  const showAppliedBadge = useCallback((action: ShortcutAction) => {
    setAppliedAction(action);
    if (appliedTimerRef.current) {
      clearTimeout(appliedTimerRef.current);
    }
    appliedTimerRef.current = setTimeout(() => {
      appliedTimerRef.current = null;
      if (mountedRef.current) setAppliedAction(null);
    }, 2000);
  }, []);

  // Capture shortcut keystrokes while recording.
  useEffect(() => {
    if (recordingAction === null) return;
    const action = recordingAction;

    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();

      if (event.key === "Escape") {
        requestTokenRef.current += 1;
        recordingActionRef.current = null;
        setRecordingAction(null);
        setShortcutError(null);
        return;
      }

      const result = keyboardEventToAccelerator(event);
      if (result === null) return;

      if ("error" in result) {
        requestTokenRef.current += 1;
        setShortcutError({ action, message: result.error });
        return;
      }

      const accelerator = result.accelerator;
      const token = ++requestTokenRef.current;
      setShortcutError(null);

      void (async () => {
        try {
          const availability = await settingsBridge.checkShortcutAvailability(
            action,
            accelerator
          );
          if (!mountedRef.current || token !== requestTokenRef.current) return;

          if (!availability.available) {
            recordingActionRef.current = null;
            setRecordingAction(null);
            setShortcutError({
              action,
              message:
                availability.conflictReason || t("settings.keys.conflictFallback"),
            });
            return;
          }

          const current = settingsRef.current;
          if (!current) {
            recordingActionRef.current = null;
            setRecordingAction(null);
            return;
          }

          const updated = await settingsBridge.updateShortcuts({
            ...current.shortcuts,
            [action]: accelerator,
          });
          if (!mountedRef.current || token !== requestTokenRef.current) return;

          recordingActionRef.current = null;
          setRecordingAction(null);
          onSettingsChange(updated);
          setShortcutError(null);
          showAppliedBadge(action);
        } catch (error) {
          if (!mountedRef.current || token !== requestTokenRef.current) return;
          recordingActionRef.current = null;
          setRecordingAction(null);
          setShortcutError({ action, message: getErrorMessage(error) });
        }
      })();
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recordingAction, showAppliedBadge, onSettingsChange, t]);

  const handleStartRecording = (action: ShortcutAction) => {
    requestTokenRef.current += 1;
    recordingActionRef.current = action;
    setRecordingAction(action);
    setShortcutError(null);
    setAppliedAction(null);
    if (appliedTimerRef.current) {
      clearTimeout(appliedTimerRef.current);
      appliedTimerRef.current = null;
    }
  };

  const applyShortcutValue = useCallback(
    async (action: ShortcutAction, value: string | null) => {
      const current = settingsRef.current;
      if (!current) return;
      const token = ++requestTokenRef.current;
      try {
        const updated = await settingsBridge.updateShortcuts({
          ...current.shortcuts,
          [action]: value,
        });
        if (!mountedRef.current || token !== requestTokenRef.current) return;
        onSettingsChange(updated);
        setShortcutError(null);
        showAppliedBadge(action);
      } catch (error) {
        if (!mountedRef.current || token !== requestTokenRef.current) return;
        setShortcutError({ action, message: getErrorMessage(error) });
      }
    },
    [showAppliedBadge, onSettingsChange]
  );

  const handleClearShortcut = (action: ShortcutAction) => {
    recordingActionRef.current = null;
    setRecordingAction(null);
    setShortcutError(null);
    void applyShortcutValue(action, null);
  };

  const handleRestoreDefaultShortcut = (action: ShortcutAction) => {
    recordingActionRef.current = null;
    setRecordingAction(null);
    setShortcutError(null);
    void applyShortcutValue(action, DEFAULT_SHORTCUTS[action]);
  };

  const showResetSlot = SHORTCUT_ROWS.some(
    ({ action }) =>
      Boolean(settings.shortcuts[action]) &&
      settings.shortcuts[action] !== DEFAULT_SHORTCUTS[action]
  );

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("settings.keys.globalGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        {SHORTCUT_ROWS.map(({ action, labelKey, statusKey }, index) => {
          const value = settings.shortcuts[action];
          const formatted = formatShortcutLabel(value);
          const isRecording = recordingAction === action;
          const rowError =
            shortcutError?.action === action ? shortcutError.message : null;
          const statusConflict = settings.shortcutStatus?.[statusKey] ?? null;
          const hasValue = Boolean(value);
          const isDefault = value === DEFAULT_SHORTCUTS[action];

          const clearBtn = (
            <Tooltip content={t("settings.keys.clear")}>
              <button
                type="button"
                aria-label={t("settings.keys.clear")}
                onClick={() => handleClearShortcut(action)}
                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                style={{ color: SETTINGS_THEME.muted }}
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
          );

          const resetBtn = (
            <Tooltip content={t("common.resetDefault")}>
              <button
                type="button"
                aria-label={t("common.resetDefault")}
                onClick={() => handleRestoreDefaultShortcut(action)}
                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                style={{ color: SETTINGS_THEME.muted }}
              >
                <RotateCcw className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
          );

          const emptySlot = (
            <span className="h-7 w-7 shrink-0" aria-hidden="true" />
          );

          return (
            <div
              key={action}
              className={
                index > 0 ? "border-t px-3.5 py-2.5" : "px-3.5 py-2.5"
              }
              style={{ borderColor: SETTINGS_THEME.border }}
            >
              <div className="flex items-center justify-between gap-3">
                <span className="shrink-0 text-[13px] font-semibold">
                  {t(labelKey)}
                </span>

                <div className="flex min-w-0 items-center justify-end gap-1.5">
                  {appliedAction === action && (
                    <span className="shrink-0 rounded-full bg-emerald-100 px-2 py-0.5 text-[10px] font-semibold text-emerald-700">
                      {t("settings.keys.active")}
                    </span>
                  )}

                  <button
                    type="button"
                    onClick={() => handleStartRecording(action)}
                    className={`inline-flex h-7 min-w-[152px] shrink items-center justify-center rounded-lg border px-2.5 text-[11.5px] whitespace-nowrap transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 ${
                      isRecording ? "font-medium" : ""
                    }`}
                    style={{
                      backgroundColor: isRecording
                        ? "rgba(232, 132, 78, 0.10)"
                        : "#FFFBEA",
                      borderColor: isRecording
                        ? SETTINGS_THEME.accent
                        : SETTINGS_THEME.borderStrong,
                      color: isRecording
                        ? SETTINGS_THEME.accent
                        : SETTINGS_THEME.text,
                      boxShadow: isRecording
                        ? "0 0 0 3px rgba(232, 132, 78, 0.15)"
                        : undefined,
                    }}
                  >
                    {isRecording ? (
                      t("settings.keys.recording")
                    ) : formatted ? (
                      <KeycapSequence label={formatted} />
                    ) : (
                      <span style={{ color: SETTINGS_THEME.faint }}>
                        {t("common.notSet")}
                      </span>
                    )}
                  </button>

                  {showResetSlot ? (
                    <>
                      {hasValue ? clearBtn : emptySlot}
                      {!isDefault ? resetBtn : emptySlot}
                    </>
                  ) : hasValue ? (
                    clearBtn
                  ) : !isDefault ? (
                    resetBtn
                  ) : (
                    emptySlot
                  )}
                </div>
              </div>

              {rowError && (
                <div
                  role="alert"
                  className="mt-1.5 flex items-start gap-1 text-[11px] font-medium text-red-600"
                >
                  <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                  <span className="break-all">{rowError}</span>
                </div>
              )}

              {statusConflict && (
                <div className="mt-1.5 flex items-start gap-1 text-[11px] font-medium text-amber-600">
                  <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                  <span className="break-all">{statusConflict}</span>
                </div>
              )}
            </div>
          );
        })}
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.keys.inNoteGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex items-center justify-between gap-4 px-3.5 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold">
              {t("settings.keys.inNoteTitle")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.keys.inNoteDesc")}
            </p>
          </div>
          <button
            type="button"
            onClick={() => fireAndForget(cheatsheetBridge.openWindow())}
            className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
          >
            <BookOpen className="h-3.5 w-3.5 shrink-0" />
            <span>{t("settings.keys.openCheatSheet")}</span>
          </button>
        </div>
      </section>
    </div>
  );
}
