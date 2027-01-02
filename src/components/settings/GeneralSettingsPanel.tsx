import { AlertTriangle, Folder } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { settingsBridge } from "../../lib/bridge";
import { setLocale, useI18n } from "../../lib/i18n";
import type {
  AppLanguage,
  DirectorySwitchMode,
  SettingsSnapshot,
  UnreadableFile,
} from "../../types/settings";
import { MarkdownFileAssocCard } from "../MarkdownFileAssocCard";
import { UnreferencedAssetsPanel } from "../UnreferencedAssetsPanel";
import { PrivacySettingsSection } from "./PrivacySettingsSection";
import {
  fireAndForget,
  getErrorMessage,
  GHOST_BUTTON_CLASS,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  SETTINGS_THEME,
  SettingsSwitch,
} from "./settingsUi";

interface PendingDirectoryChange {
  kind: "change" | "reset";
  targetDir: string;
}

interface DirectoryFeedback {
  type: "success" | "error";
  message: string;
}

interface GeneralSettingsPanelProps {
  settings: SettingsSnapshot;
  onSettingsChange: (next: SettingsSnapshot) => void;
}

export function GeneralSettingsPanel({
  settings,
  onSettingsChange,
}: GeneralSettingsPanelProps) {
  const { t } = useI18n();
  const mountedRef = useRef(true);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  const [languageSaving, setLanguageSaving] = useState(false);
  const [languageError, setLanguageError] = useState<string | null>(null);

  const [pendingDirChange, setPendingDirChange] =
    useState<PendingDirectoryChange | null>(null);
  const [dirBusy, setDirBusy] = useState(false);
  const [dirFeedback, setDirFeedback] = useState<DirectoryFeedback | null>(
    null
  );

  const [autostartBusy, setAutostartBusy] = useState(false);
  const [autostartError, setAutostartError] = useState<string | null>(null);

  const [unreadableFiles, setUnreadableFiles] = useState<UnreadableFile[]>([]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // Refresh unreadable-file diagnostics whenever the notes directory changes or window regains focus.
  const currentNotesDir = settings.notesDir;
  useEffect(() => {
    if (!currentNotesDir || typeof settingsBridge.getUnreadableFiles !== "function") {
      return;
    }
    let active = true;
    const refreshUnreadableFiles = () => {
      fireAndForget(
        Promise.resolve(settingsBridge.getUnreadableFiles()).then((files) => {
          if (active && Array.isArray(files)) {
            setUnreadableFiles(files);
          }
        })
      );
    };
    refreshUnreadableFiles();
    window.addEventListener("focus", refreshUnreadableFiles);
    return () => {
      active = false;
      window.removeEventListener("focus", refreshUnreadableFiles);
    };
  }, [currentNotesDir]);

  const handlePickDirectory = async () => {
    if (dirBusy) return;
    setDirBusy(true);
    setDirFeedback(null);
    try {
      const picked = await settingsBridge.pickNotesDirectory();
      if (!mountedRef.current) return;
      if (picked) {
        setPendingDirChange({ kind: "change", targetDir: picked });
      }
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: t("settings.general.pickDirFailed", { error: getErrorMessage(error) }),
      });
    } finally {
      if (mountedRef.current) setDirBusy(false);
    }
  };

  const handleOpenNotesDirectory = async () => {
    try {
      await settingsBridge.openNotesDirectory();
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: t("settings.general.openDirFailed", { error: getErrorMessage(error) }),
      });
    }
  };

  const handleRequestResetDirectory = () => {
    const current = settingsRef.current;
    if (!current || !current.isCustomNotesDir) return;
    setDirFeedback(null);
    setPendingDirChange({
      kind: "reset",
      targetDir: current.defaultNotesDir,
    });
  };

  const handleConfirmDirectoryChange = async (mode: DirectorySwitchMode) => {
    const pending = pendingDirChange;
    if (!pending || dirBusy) return;
    setDirBusy(true);
    setDirFeedback(null);
    try {
      const updated =
        pending.kind === "reset"
          ? await settingsBridge.resetNotesDirectory(mode)
          : await settingsBridge.changeNotesDirectory(pending.targetDir, mode);
      if (!mountedRef.current) return;
      onSettingsChange(updated);
      setPendingDirChange(null);
      setDirFeedback({ type: "success", message: t("settings.general.dirSwitched") });
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: t("settings.general.switchDirFailed", { error: getErrorMessage(error) }),
      });
    } finally {
      if (mountedRef.current) setDirBusy(false);
    }
  };

  const handleToggleAutostart = async () => {
    const current = settingsRef.current;
    if (!current || autostartBusy || !current.autostartSupported) return;
    setAutostartBusy(true);
    setAutostartError(null);
    try {
      const updated = await settingsBridge.setAutostartEnabled(
        !current.autostartEnabled
      );
      if (!mountedRef.current) return;
      onSettingsChange(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setAutostartError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setAutostartBusy(false);
    }
  };

  const handleOpenSystemStartupSettings = async () => {
    try {
      await settingsBridge.openSystemStartupSettings();
    } catch (error) {
      if (!mountedRef.current) return;
      setAutostartError(getErrorMessage(error));
    }
  };

  const handleChangeLanguage = async (nextLanguage: AppLanguage) => {
    const current = settingsRef.current;
    if (!current || languageSaving || current.language === nextLanguage) return;
    setLanguageSaving(true);
    setLanguageError(null);
    try {
      const next = await settingsBridge.setAppLanguage(nextLanguage);
      if (!mountedRef.current) return;
      onSettingsChange(next);
      setLocale(next.resolvedLanguage);
    } catch (error) {
      if (!mountedRef.current) return;
      setLanguageError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setLanguageSaving(false);
    }
  };

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("settings.general.storageGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-2.5 p-3.5">
          <div>
            <div className="text-[13px] font-semibold">
              {t("settings.general.notesDir")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.general.notesDirDesc")}
            </p>
          </div>

          {settings.envOverrideDir && (
            <div
              className="rounded-lg border px-2.5 py-1.5 text-[11px] leading-relaxed"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              {t("settings.general.envOverride")}
            </div>
          )}

          <div
            className="flex items-start gap-2 rounded-lg border px-2.5 py-2 font-mono text-[11.5px] break-all select-text"
            style={{
              backgroundColor: "rgba(255, 255, 255, 0.60)",
              borderColor: SETTINGS_THEME.border,
              color: "#4B4535",
            }}
          >
            <Folder
              className="mt-0.5 h-3.5 w-3.5 shrink-0"
              style={{ color: SETTINGS_THEME.muted }}
            />
            <span className="min-w-0 flex-1">{settings.notesDir}</span>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={dirBusy}
              onClick={() => void handlePickDirectory()}
            >
              {t("settings.general.changeDir")}
            </button>
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={dirBusy}
              onClick={() => void handleOpenNotesDirectory()}
            >
              {t("settings.general.openFolder")}
            </button>
            <button
              type="button"
              className={GHOST_BUTTON_CLASS}
              disabled={dirBusy || !settings.isCustomNotesDir}
              onClick={handleRequestResetDirectory}
            >
              {t("common.resetDefault")}
            </button>
          </div>

          {unreadableFiles.length > 0 && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              <div className="flex items-start justify-between gap-2">
                <span className="flex items-center gap-1.5 font-semibold">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {t("settings.general.unreadableTitle", {
                      count: unreadableFiles.length,
                    })}
                  </span>
                </span>
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 shrink-0 px-2 text-[11px]`}
                  onClick={() => void handleOpenNotesDirectory()}
                >
                  {t("settings.general.openFolder")}
                </button>
              </div>
              <p className="mt-1 text-[11px]">
                {t("settings.general.unreadableDesc")}
              </p>
              <div className="mt-1 space-y-0.5 font-mono text-[11px]">
                {unreadableFiles.slice(0, 5).map((item) => (
                  <div key={item.fileName} className="truncate">
                    • {item.fileName}
                  </div>
                ))}
              </div>
            </div>
          )}

          {pendingDirChange && (
            <div
              className="rounded-lg border p-2.5"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.07)",
                borderColor: SETTINGS_THEME.border,
              }}
            >
              <div className="text-[11.5px] font-semibold">
                {t("settings.general.dirSwitchTitle")}
              </div>
              <div
                className="mt-1 font-mono text-[11px] break-all"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {pendingDirChange.targetDir}
              </div>
              <div className="mt-2.5 flex flex-col gap-1.5">
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} h-8 w-full`}
                  disabled={dirBusy}
                  onClick={() => void handleConfirmDirectoryChange("migrate")}
                >
                  {t("settings.general.migrateNotes")}
                </button>
                <div>
                  <button
                    type="button"
                    className={`${SECONDARY_BUTTON_CLASS} h-8 w-full`}
                    disabled={dirBusy}
                    onClick={() =>
                      void handleConfirmDirectoryChange("switchOnly")
                    }
                  >
                    {t("settings.general.switchOnly")}
                  </button>
                  <p
                    className="mt-1 text-center text-[10px] leading-snug"
                    style={{ color: SETTINGS_THEME.muted }}
                  >
                    {t("settings.general.switchOnlyDesc")}
                  </p>
                </div>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} w-full`}
                  disabled={dirBusy}
                  onClick={() => setPendingDirChange(null)}
                >
                  {t("common.cancel")}
                </button>
              </div>
            </div>
          )}

          {dirFeedback && (
            <div
              className="rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
              style={
                dirFeedback.type === "success"
                  ? {
                      backgroundColor: "rgba(5, 150, 105, 0.10)",
                      borderColor: "rgba(5, 150, 105, 0.28)",
                      color: "#047857",
                    }
                  : {
                      backgroundColor: "rgba(220, 38, 38, 0.08)",
                      borderColor: "rgba(220, 38, 38, 0.25)",
                      color: "#B91C1C",
                    }
              }
            >
              {dirFeedback.message}
            </div>
          )}
        </div>
        <UnreferencedAssetsPanel notesDir={settings.notesDir} />
      </section>

      <MarkdownFileAssocCard />

      <div className={GROUP_TITLE_CLASS}>{t("settings.general.startupGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="p-3.5">
          <div className="flex items-center justify-between gap-3.5">
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-semibold">
                {t("settings.general.autostart")}
              </div>
              <p
                className="mt-0.5 text-[11.5px] leading-relaxed"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {t("settings.general.autostartDesc")}
              </p>
            </div>
            <SettingsSwitch
              checked={settings.autostartEnabled}
              ariaLabel={t("settings.general.autostart")}
              disabled={autostartBusy || !settings.autostartSupported}
              onClick={() => void handleToggleAutostart()}
            />
          </div>

          {settings.autostartNote && (
            <div
              className="mt-2.5 rounded-lg border px-2.5 py-2"
              style={{
                backgroundColor: "rgba(255, 255, 255, 0.45)",
                borderColor: SETTINGS_THEME.border,
              }}
            >
              <p
                className="text-[11px] leading-relaxed"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {settings.autostartNote}
              </p>
              {settings.autostartMode === "msix" && (
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} mt-1.5`}
                  onClick={() => void handleOpenSystemStartupSettings()}
                >
                  {t("settings.general.openStartupSettings")}
                </button>
              )}
            </div>
          )}

          {autostartError && (
            <div
              className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.08)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {autostartError}
            </div>
          )}
        </div>
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("settings.general.languageGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold">
              {t("settings.general.language")}
            </div>
            <p
              className="mt-0.5 text-[11.5px] leading-relaxed"
              style={{ color: SETTINGS_THEME.muted }}
            >
              {t("settings.general.languageDesc")}
            </p>
          </div>
          <div
            role="radiogroup"
            aria-label={t("settings.general.languageAria")}
            className="inline-flex shrink-0 items-center rounded-lg border p-0.5"
            style={{
              backgroundColor: "rgba(80, 62, 20, 0.05)",
              borderColor: SETTINGS_THEME.border,
            }}
          >
            {(
              [
                { value: "system", label: t("settings.general.languageSystem") },
                { value: "zh-CN", label: t("settings.general.languageZhCn") },
                { value: "en", label: t("settings.general.languageEn") },
              ] as const
            ).map((option) => {
              const active = (settings.language ?? "system") === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  disabled={languageSaving}
                  onClick={() => void handleChangeLanguage(option.value)}
                  className={`rounded-md px-2.5 py-1 text-[11.5px] font-semibold transition whitespace-nowrap ${
                    active
                      ? "bg-[#E8844E] text-white shadow-sm"
                      : "text-[#7A725A] hover:text-[#23201A]"
                  }`}
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </div>
        {languageError && (
          <div
            className="border-t px-3.5 py-2 text-[11.5px] text-red-700"
            style={{ borderColor: SETTINGS_THEME.border }}
          >
            {languageError}
          </div>
        )}
      </section>

      <PrivacySettingsSection
        settings={settings}
        onSettingsChange={onSettingsChange}
      />
    </div>
  );
}
