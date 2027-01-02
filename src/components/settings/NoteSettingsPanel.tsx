import { useEffect, useRef, useState } from "react";
import { settingsBridge } from "../../lib/bridge";
import { getNoteColorLabel, useI18n } from "../../lib/i18n";
import { NOTE_COLORS, NOTE_THEMES, type NoteColor } from "../../types/note";
import {
  DEFAULT_DOCUMENT_FONT_SIZE,
  DEFAULT_NOTE_FONT_SIZE,
  MAX_DOCUMENT_FONT_SIZE,
  MAX_NOTE_FONT_SIZE,
  MIN_DOCUMENT_FONT_SIZE,
  MIN_NOTE_FONT_SIZE,
  type NewNoteMode,
  type SettingsSnapshot,
} from "../../types/settings";
import { Tooltip } from "../ui/Tooltip";
import {
  getErrorMessage,
  GROUP_TITLE_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
  SettingsSliderRow,
  useDebouncedNumberSetting,
} from "./settingsUi";

interface NoteSettingsPanelProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
}

export function NoteSettingsPanel({
  settings,
  onSettingsChange,
}: NoteSettingsPanelProps) {
  const { locale, t } = useI18n();
  const mountedRef = useRef(true);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  const [notePrefsBusy, setNotePrefsBusy] = useState(false);
  const [notePrefsError, setNotePrefsError] = useState<string | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const noteFontSize = useDebouncedNumberSetting(
    settings.noteFontSize,
    DEFAULT_NOTE_FONT_SIZE,
    settingsBridge.updateNoteFontSize,
    onSettingsChange
  );

  const documentFontSize = useDebouncedNumberSetting(
    settings.documentFontSize,
    DEFAULT_DOCUMENT_FONT_SIZE,
    settingsBridge.updateDocumentFontSize,
    onSettingsChange
  );

  const handleSelectDefaultColor = async (color: NoteColor) => {
    const current = settingsRef.current;
    if (!current || notePrefsBusy || current.defaultNoteColor === color) return;
    setNotePrefsBusy(true);
    setNotePrefsError(null);
    try {
      const updated = await settingsBridge.updateDefaultNoteColor(color);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setNotePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setNotePrefsBusy(false);
    }
  };

  const handleSelectNewNoteMode = async (mode: NewNoteMode) => {
    const current = settingsRef.current;
    if (!current || notePrefsBusy || current.newNoteMode === mode) return;
    setNotePrefsBusy(true);
    setNotePrefsError(null);
    try {
      const updated = await settingsBridge.updateNewNoteMode(mode);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setNotePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setNotePrefsBusy(false);
    }
  };

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("settings.note.newNoteGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        {/* Default note color */}
        <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold">
              {t("settings.note.defaultColor")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.note.defaultColorDesc")}
            </p>
          </div>
          <div
            className="flex shrink-0 items-center gap-2"
            role="radiogroup"
            aria-label={t("settings.note.defaultColorAria")}
          >
            {NOTE_COLORS.map((color) => {
              const theme = NOTE_THEMES[color];
              const isSelected = settings.defaultNoteColor === color;
              return (
                <Tooltip key={color} content={getNoteColorLabel(color, locale)}>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={isSelected}
                    aria-label={t("settings.note.defaultColorOptionAria", {
                      color: getNoteColorLabel(color, locale),
                    })}
                    disabled={notePrefsBusy}
                    onClick={() => void handleSelectDefaultColor(color)}
                    className="h-[22px] w-[22px] rounded-full transition-transform hover:scale-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60"
                    style={{
                      backgroundColor: theme.swatch,
                      boxShadow: isSelected
                        ? `inset 0 0 0 1px rgba(0, 0, 0, 0.10), 0 0 0 2px ${SETTINGS_THEME.background}, 0 0 0 3.5px ${SETTINGS_THEME.text}`
                        : "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                    }}
                  />
                </Tooltip>
              );
            })}
          </div>
        </div>

        {/* New note mode */}
        <div
          className="flex items-center justify-between gap-3.5 border-t px-3.5 py-3"
          style={{ borderColor: SETTINGS_THEME.border }}
        >
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold">
              {t("settings.note.plusMode")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.note.plusModeDesc")}
            </p>
          </div>
          <div
            role="radiogroup"
            aria-label={t("settings.note.plusModeAria")}
            className="inline-flex shrink-0 gap-0.5 rounded-[9px] border p-0.5"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              borderColor: "rgba(80, 62, 20, 0.08)",
            }}
          >
            {(
              [
                { value: "window", label: t("settings.note.modeWindow") },
                { value: "tab", label: t("settings.note.modeTab") },
              ] as const
            ).map(({ value, label }) => {
              const isSelected = settings.newNoteMode === value;
              return (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={isSelected}
                  disabled={notePrefsBusy}
                  onClick={() => void handleSelectNewNoteMode(value)}
                  className={`h-6 rounded-[7px] px-2.5 text-[11.5px] whitespace-nowrap transition disabled:cursor-not-allowed disabled:opacity-60 ${
                    isSelected
                      ? "bg-[#FFFDF4] font-semibold text-[#23201A] shadow-[0_1px_2px_rgba(80,62,20,0.16),0_0_0_1px_rgba(80,62,20,0.05)]"
                      : "text-[#7A725A] hover:text-[#23201A]"
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>
        </div>

        {notePrefsError && (
          <div
            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
            style={{
              borderColor: SETTINGS_THEME.border,
              backgroundColor: "rgba(220, 38, 38, 0.06)",
            }}
          >
            {notePrefsError}
          </div>
        )}
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.note.fontGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <SettingsSliderRow
          label={t("settings.note.noteFontSize")}
          description={t("settings.note.noteFontSizeDesc", {
            min: MIN_NOTE_FONT_SIZE,
            max: MAX_NOTE_FONT_SIZE,
          })}
          min={MIN_NOTE_FONT_SIZE}
          max={MAX_NOTE_FONT_SIZE}
          defaultValue={DEFAULT_NOTE_FONT_SIZE}
          value={noteFontSize.draft}
          resetAriaLabel={t("settings.note.resetNoteFontSize")}
          error={noteFontSize.error}
          onChange={noteFontSize.handleInput}
          onReset={noteFontSize.handleReset}
        />

        <SettingsSliderRow
          label={t("settings.note.documentFontSize")}
          description={t("settings.note.documentFontSizeDesc", {
            min: MIN_DOCUMENT_FONT_SIZE,
            max: MAX_DOCUMENT_FONT_SIZE,
          })}
          min={MIN_DOCUMENT_FONT_SIZE}
          max={MAX_DOCUMENT_FONT_SIZE}
          defaultValue={DEFAULT_DOCUMENT_FONT_SIZE}
          value={documentFontSize.draft}
          resetAriaLabel={t("settings.note.resetDocumentFontSize")}
          error={documentFontSize.error}
          borderTop
          onChange={documentFontSize.handleInput}
          onReset={documentFontSize.handleReset}
        />
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.note.tabsGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="px-3.5 py-3">
          <div className="text-[13px] font-semibold">
            {t("settings.note.tabsTitle")}
          </div>
          <p
            className="mt-0.5 text-[11.5px] leading-relaxed"
            style={{ color: SETTINGS_THEME.muted }}
          >
            {t("settings.note.tabsDesc")}
          </p>
        </div>
      </section>
    </div>
  );
}
