import { useEffect, useMemo, useRef, useState } from "react";
import { settingsBridge } from "../../lib/bridge";
import { useI18n } from "../../lib/i18n";
import { NOTE_THEMES } from "../../types/note";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_DOCK_STRIP_WIDTH,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MAX_DOCK_STRIP_WIDTH,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
  MIN_DOCK_STRIP_WIDTH,
  type DockHideMode,
  type SettingsSnapshot,
} from "../../types/settings";
import {
  getErrorMessage,
  GROUP_TITLE_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
  SettingsSliderRow,
  useDebouncedNumberSetting,
} from "./settingsUi";

const DOCK_PREVIEW_HEIGHT = 148;
const DOCK_PREVIEW_GAP = 6;
const DOCK_PREVIEW_HANDLES: Array<{
  id: string;
  fy: number;
  fh: number;
  background: string;
  borderTopColor: string;
  borderLeftColor: string;
  borderBottomColor: string;
}> = [
  {
    id: "m1",
    fy: 0.08,
    fh: 0.42,
    background: NOTE_THEMES.yellow.headerBg,
    borderTopColor: NOTE_THEMES.yellow.border,
    borderLeftColor: NOTE_THEMES.yellow.border,
    borderBottomColor: NOTE_THEMES.yellow.border,
  },
  {
    id: "m2",
    fy: 0.24,
    fh: 0.42,
    background: NOTE_THEMES.sky.headerBg,
    borderTopColor: NOTE_THEMES.sky.border,
    borderLeftColor: NOTE_THEMES.sky.border,
    borderBottomColor: NOTE_THEMES.sky.border,
  },
  {
    id: "m3",
    fy: 0.54,
    fh: 0.42,
    background: `linear-gradient(180deg, ${NOTE_THEMES.mint.headerBg} 0% 33.33%, ${NOTE_THEMES.pink.headerBg} 33.33% 66.66%, ${NOTE_THEMES.lavender.headerBg} 66.66% 100%)`,
    borderTopColor: NOTE_THEMES.mint.border,
    borderLeftColor: NOTE_THEMES.pink.border,
    borderBottomColor: NOTE_THEMES.lavender.border,
  },
];

function computePreviewHandles(handleLength: number) {
  const handles = DOCK_PREVIEW_HANDLES.map((item) => {
    const y = item.fy * DOCK_PREVIEW_HEIGHT;
    const h = item.fh * DOCK_PREVIEW_HEIGHT;
    const start = y + h / 2 - handleLength / 2;
    return {
      ...item,
      start,
      len: handleLength,
    };
  });

  let prevEnd = -Infinity;
  for (const h of handles) {
    if (h.start < prevEnd + DOCK_PREVIEW_GAP) {
      h.start = prevEnd + DOCK_PREVIEW_GAP;
    }
    prevEnd = h.start + h.len;
  }

  const overflow = prevEnd - (DOCK_PREVIEW_HEIGHT - 8);
  if (overflow > 0) {
    const maxShift = Math.max(0, handles[0].start - 6);
    const shift = Math.min(overflow, maxShift);
    for (const h of handles) {
      h.start -= shift;
    }
  }

  return handles;
}

interface DockSettingsPanelProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
}

export function DockSettingsPanel({
  settings,
  onSettingsChange,
}: DockSettingsPanelProps) {
  const { t } = useI18n();
  const mountedRef = useRef(true);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  const [dockModeBusy, setDockModeBusy] = useState(false);
  const [dockModeError, setDockModeError] = useState<string | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const dockStripWidth = useDebouncedNumberSetting(
    settings.dockStripWidth,
    DEFAULT_DOCK_STRIP_WIDTH,
    settingsBridge.updateDockStripWidth,
    onSettingsChange
  );

  const dockPeekWidth = useDebouncedNumberSetting(
    settings.dockPeekWidth,
    DEFAULT_DOCK_PEEK_WIDTH,
    settingsBridge.updateDockPeekWidth,
    onSettingsChange
  );

  const dockHandleLength = useDebouncedNumberSetting(
    settings.dockHandleLength,
    DEFAULT_DOCK_HANDLE_LENGTH,
    settingsBridge.updateDockHandleLength,
    onSettingsChange
  );

  const handleSelectDockHideMode = async (mode: DockHideMode) => {
    const current = settingsRef.current;
    if (!current || dockModeBusy || current.dockHideMode === mode) return;
    setDockModeBusy(true);
    setDockModeError(null);
    try {
      const updated = await settingsBridge.updateDockHideMode(mode);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setDockModeError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setDockModeBusy(false);
    }
  };

  const activeDockHideMode: DockHideMode =
    settings.dockHideMode ?? DEFAULT_DOCK_HIDE_MODE;
  const previewHandles = useMemo(
    () => computePreviewHandles(dockHandleLength.draft),
    [dockHandleLength.draft]
  );
  const previewCornerRadius = Math.min(6, Math.max(2, dockPeekWidth.draft));
  const previewStripCornerRadius = Math.min(
    8,
    Math.max(2, dockStripWidth.draft)
  );

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("settings.dock.styleGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold">
              {t("settings.dock.hideStyle")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {activeDockHideMode === "strip"
                ? t("settings.dock.stripDesc")
                : t("settings.dock.tagDesc")}
            </p>
          </div>
          <div
            role="radiogroup"
            aria-label={t("settings.dock.hideStyleAria")}
            className="inline-flex shrink-0 gap-0.5 rounded-[9px] border p-0.5"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.06)",
              borderColor: "rgba(80, 62, 20, 0.08)",
            }}
          >
            {(
              [
                { value: "strip", label: t("settings.dock.strip") },
                { value: "tag", label: t("settings.dock.tag") },
              ] as const
            ).map(({ value, label }) => {
              const isSelected = activeDockHideMode === value;
              return (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={isSelected}
                  disabled={dockModeBusy}
                  onClick={() => void handleSelectDockHideMode(value)}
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

        {dockModeError && (
          <div
            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
            style={{
              borderColor: SETTINGS_THEME.border,
              backgroundColor: "rgba(220, 38, 38, 0.06)",
            }}
          >
            {dockModeError}
          </div>
        )}
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.dock.previewGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="px-3.5 pb-3.5 pt-3">
          <div
            className="mb-2 flex items-center justify-between gap-2 text-[11px]"
            style={{ color: SETTINGS_THEME.muted }}
          >
            <span>
              {activeDockHideMode === "strip"
                ? t("settings.dock.previewStrip")
                : t("settings.dock.previewTag")}
            </span>
            <span className="shrink-0">
              {activeDockHideMode === "strip"
                ? t("settings.dock.previewStripWidth", {
                    width: dockStripWidth.draft,
                  })
                : t("settings.dock.previewMultiColor")}
            </span>
          </div>

          <div
            role="img"
            className="relative h-[148px] w-full overflow-hidden rounded-lg"
            style={{
              background: "linear-gradient(135deg, #D7DEE6, #E9E1D3)",
              boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.07)",
            }}
            aria-label={t("settings.dock.previewAria")}
          >
            {activeDockHideMode === "strip" ? (
              <div
                className="absolute right-0 top-1/2 h-[104px] -translate-y-1/2 overflow-hidden transition-[width] duration-150"
                style={{
                  width: `${dockStripWidth.draft}px`,
                  backgroundColor: NOTE_THEMES.yellow.headerBg,
                  borderStyle: "solid",
                  borderWidth: "1px 0 1px 1px",
                  borderColor: NOTE_THEMES.yellow.border,
                  borderRadius: `${previewStripCornerRadius}px 0 0 ${previewStripCornerRadius}px`,
                  boxShadow: "0 2px 7px -1px rgba(60, 45, 10, 0.18)",
                }}
              />
            ) : (
              previewHandles.map((handle) => (
                <div
                  key={handle.id}
                  className="absolute right-0 transition-[top,height] duration-150"
                  style={{
                    top: `${handle.start}px`,
                    width: `${dockPeekWidth.draft}px`,
                    height: `${handle.len}px`,
                    background: handle.background,
                    borderStyle: "solid",
                    borderWidth: "1px 0 1px 1px",
                    borderTopColor: handle.borderTopColor,
                    borderLeftColor: handle.borderLeftColor,
                    borderBottomColor: handle.borderBottomColor,
                    borderRadius: `${previewCornerRadius}px 0 0 ${previewCornerRadius}px`,
                    boxShadow: "0 2px 7px -1px rgba(60, 45, 10, 0.22)",
                  }}
                />
              ))
            )}
          </div>
        </div>
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.dock.sizeGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        {activeDockHideMode === "strip" ? (
          <SettingsSliderRow
            label={t("settings.dock.stripWidth")}
            description={t("settings.dock.stripWidthDesc", {
              min: MIN_DOCK_STRIP_WIDTH,
              max: MAX_DOCK_STRIP_WIDTH,
            })}
            min={MIN_DOCK_STRIP_WIDTH}
            max={MAX_DOCK_STRIP_WIDTH}
            defaultValue={DEFAULT_DOCK_STRIP_WIDTH}
            value={dockStripWidth.draft}
            resetAriaLabel={t("settings.dock.resetStripWidth")}
            error={dockStripWidth.error}
            onChange={dockStripWidth.handleInput}
            onReset={dockStripWidth.handleReset}
          />
        ) : (
          <>
            <SettingsSliderRow
              label={t("settings.dock.peekWidth")}
              description={t("settings.dock.peekWidthDesc", {
                min: MIN_DOCK_PEEK_WIDTH,
                max: MAX_DOCK_PEEK_WIDTH,
              })}
              min={MIN_DOCK_PEEK_WIDTH}
              max={MAX_DOCK_PEEK_WIDTH}
              defaultValue={DEFAULT_DOCK_PEEK_WIDTH}
              value={dockPeekWidth.draft}
              resetAriaLabel={t("settings.dock.resetPeekWidth")}
              error={dockPeekWidth.error}
              onChange={dockPeekWidth.handleInput}
              onReset={dockPeekWidth.handleReset}
            />

            <SettingsSliderRow
              label={t("settings.dock.handleLength")}
              description={t("settings.dock.handleLengthDesc", {
                min: MIN_DOCK_HANDLE_LENGTH,
                max: MAX_DOCK_HANDLE_LENGTH,
              })}
              min={MIN_DOCK_HANDLE_LENGTH}
              max={MAX_DOCK_HANDLE_LENGTH}
              defaultValue={DEFAULT_DOCK_HANDLE_LENGTH}
              value={dockHandleLength.draft}
              resetAriaLabel={t("settings.dock.resetHandleLength")}
              error={dockHandleLength.error}
              borderTop
              onChange={dockHandleLength.handleInput}
              onReset={dockHandleLength.handleReset}
            />
          </>
        )}
      </section>
    </div>
  );
}
