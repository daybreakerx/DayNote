import {
  AlertTriangle,
  Info,
  Keyboard,
  PanelRightClose,
  Settings as SettingsIcon,
  Sparkles,
  StickyNote,
  User,
  X,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { settingsBridge, syncBridge, updaterBridge } from "../lib/bridge";
import { useI18n, type TranslationKey } from "../lib/i18n";
import { shouldShowSettingsAccountDot } from "../lib/syncAlert";
import { SCROLLABLE_CLASS } from "../lib/uiTheme";
import {
  isWin10CssFrame,
  useRevealUtilityWindow,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import type { SettingsSnapshot } from "../types/settings";
import type { SyncSnapshot } from "../types/sync";
import {
  shouldShowAboutUpdateDot,
  type UpdateStatusPayload,
} from "../types/updater";
import { AboutSettingsPanel } from "./settings/AboutSettingsPanel";
import { AccountSettingsPanel } from "./settings/AccountSettingsPanel";
import { DockSettingsPanel } from "./settings/DockSettingsPanel";
import { GeneralSettingsPanel } from "./settings/GeneralSettingsPanel";
import { KeysSettingsPanel } from "./settings/KeysSettingsPanel";
import { McpSettingsPanel } from "./settings/McpSettingsPanel";
import { NoteSettingsPanel } from "./settings/NoteSettingsPanel";
import {
  fireAndForget,
  getErrorMessage,
  SETTINGS_THEME,
} from "./settings/settingsUi";
import { AppIcon } from "./ui/AppIcon";
import { Tooltip } from "./ui/Tooltip";

type SettingsSectionId =
  | "account"
  | "mcp"
  | "general"
  | "note"
  | "dock"
  | "keys"
  | "about";

interface SidebarNavItem {
  id: SettingsSectionId;
  labelKey: TranslationKey;
  icon: LucideIcon;
  dividerAfter?: boolean;
}

const SIDEBAR_ITEMS: SidebarNavItem[] = [
  { id: "account", labelKey: "settings.nav.account", icon: User },
  { id: "mcp", labelKey: "settings.nav.mcp", icon: Sparkles, dividerAfter: true },
  { id: "general", labelKey: "settings.nav.general", icon: SettingsIcon },
  { id: "note", labelKey: "settings.nav.note", icon: StickyNote },
  { id: "dock", labelKey: "settings.nav.dock", icon: PanelRightClose },
  { id: "keys", labelKey: "settings.nav.keys", icon: Keyboard },
  { id: "about", labelKey: "settings.nav.about", icon: Info },
];

function isSettingsSectionId(value: string | null): value is SettingsSectionId {
  return (
    value === "account" ||
    value === "mcp" ||
    value === "general" ||
    value === "note" ||
    value === "dock" ||
    value === "keys" ||
    value === "about"
  );
}

export function SettingsWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [isFirstRunOnboarding] = useState<boolean>(() => {
    if (typeof window === "undefined") return false;
    return new URLSearchParams(window.location.search).get("onboarding") === "1";
  });
  const [activeSection, setActiveSection] = useState<SettingsSectionId>(() => {
    if (typeof window === "undefined") return "general";
    const param = new URLSearchParams(window.location.search).get("section");
    return isSettingsSectionId(param) ? param : "general";
  });
  const [settings, setSettings] = useState<SettingsSnapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  useRevealUtilityWindow(settings !== null || loadError !== null);

  const [syncSnapshot, setSyncSnapshot] = useState<SyncSnapshot | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatusPayload | null>(
    null
  );
  const [isRecordingShortcut, setIsRecordingShortcut] = useState(false);
  const [isSubModalOpen, setIsSubModalOpen] = useState(false);

  const closeWindow = useCallback(() => {
    fireAndForget(settingsBridge.closeWindow());
  }, []);

  // Subscribe to cloud sync snapshot updates & deep-link section selection.
  useEffect(() => {
    let active = true;
    let unlistenSync: (() => void) | undefined;
    let unlistenSection: (() => void) | undefined;

    fireAndForget(
      syncBridge
        .subscribeSyncChanged((snap) => {
          if (active && snap) setSyncSnapshot(snap);
        })
        .then((fn) => {
          if (active) unlistenSync = fn;
          else fn();
        })
    );

    fireAndForget(
      syncBridge
        .subscribeSettingsSection((section) => {
          if (active && isSettingsSectionId(section)) {
            setActiveSection(section);
          }
        })
        .then((fn) => {
          if (active) unlistenSection = fn;
          else fn();
        })
    );

    fireAndForget(
      syncBridge.getSnapshot().then((snap) => {
        if (active && snap) setSyncSnapshot(snap);
      })
    );

    return () => {
      active = false;
      unlistenSync?.();
      unlistenSection?.();
    };
  }, []);

  // Subscribe to updater state & initialize current status for sidebar dot and About section.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        updaterBridge.subscribeStatus((payload) => {
          if (active && payload) setUpdateStatus(payload);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) unlisten = off;
        else off();
      })
    );

    fireAndForget(
      Promise.resolve(updaterBridge.getStatus()).then((status) => {
        if (active && status) setUpdateStatus(status);
      })
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  // Subscribe first so no settings transition is missed, then fetch current snapshot.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let updatedByEvent = false;

    fireAndForget(
      Promise.resolve(
        settingsBridge.subscribeSettingsChanged((snapshot) => {
          if (!active || !snapshot) return;
          updatedByEvent = true;
          setSettings(snapshot);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unlisten = off;
        } else {
          off();
        }
      })
    );

    fireAndForget(
      Promise.resolve(settingsBridge.getSettings()).then(
        (snapshot) => {
          if (!active || !snapshot) return;
          setLoadError(null);
          if (!updatedByEvent) setSettings(snapshot);
        },
        (error) => {
          if (!active || updatedByEvent) return;
          setLoadError(getErrorMessage(error));
        }
      )
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  // Escape closes the settings window only when not recording a shortcut or showing a modal.
  useEffect(() => {
    if (isRecordingShortcut || isSubModalOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeWindow();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeWindow, isRecordingShortcut, isSubModalOpen]);

  const handleSelectSection = useCallback((nextSection: SettingsSectionId) => {
    setIsRecordingShortcut(false);
    setIsSubModalOpen(false);
    setActiveSection(nextSection);
  }, []);

  const activeNav =
    SIDEBAR_ITEMS.find((item) => item.id === activeSection) ?? SIDEBAR_ITEMS[0];

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex h-full w-full overflow-hidden border select-none ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: SETTINGS_THEME.background,
          color: SETTINGS_THEME.text,
          borderColor: SETTINGS_THEME.border,
        }}
      >
        {/* Left Sidebar */}
        <aside
          className="flex w-[180px] shrink-0 flex-col border-r px-2.5 pb-3 pt-3.5"
          style={{
            backgroundColor: SETTINGS_THEME.sidebar,
            borderColor: SETTINGS_THEME.border,
          }}
        >
          <div
            data-tauri-drag-region
            className="flex items-center gap-2.5 px-1.5 pb-4 pt-0.5"
          >
            <span data-tauri-drag-region className="inline-flex">
              <AppIcon size="sm" />
            </span>
            <span
              data-tauri-drag-region
              className="text-[13.5px] font-semibold tracking-tight"
            >
              {t("settings.title")}
            </span>
          </div>

          <nav aria-label={t("settings.navAria")} className="flex flex-col gap-0.5">
            {SIDEBAR_ITEMS.map(({ id, labelKey, icon: Icon, dividerAfter }) => {
              const isActive = activeSection === id;
              const showAccountAlertDot =
                id === "account" && shouldShowSettingsAccountDot(syncSnapshot);
              const showAboutUpdateDot =
                id === "about" &&
                shouldShowAboutUpdateDot(
                  updateStatus,
                  settings?.skippedUpdateVersion
                );
              const showNavDot = showAccountAlertDot || showAboutUpdateDot;
              return (
                <div key={id}>
                  <button
                    type="button"
                    aria-current={isActive ? "page" : undefined}
                    onClick={() => handleSelectSection(id)}
                    className={`flex h-[33px] w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left text-[12.5px] transition ${
                      isActive
                        ? "font-semibold text-[#23201A]"
                        : "text-[#6E6754] hover:bg-white/40 hover:text-[#23201A]"
                    }`}
                    style={
                      isActive
                        ? {
                            backgroundColor: "rgba(255, 253, 244, 0.85)",
                            boxShadow: `0 1px 2px rgba(80, 62, 20, 0.10), 0 0 0 1px ${SETTINGS_THEME.border}`,
                          }
                        : undefined
                    }
                  >
                    <Icon
                      className="h-[15px] w-[15px] shrink-0"
                      style={{
                        color: isActive ? SETTINGS_THEME.accent : "currentColor",
                      }}
                    />
                    <span className="min-w-0 flex-1 truncate">{t(labelKey)}</span>
                    {showNavDot && (
                      <span
                        className="h-1.5 w-1.5 shrink-0 rounded-full"
                        style={{ backgroundColor: SETTINGS_THEME.accent }}
                      />
                    )}
                  </button>
                  {dividerAfter && (
                    <div
                      className="mx-2 my-1.5 h-px opacity-75"
                      style={{ backgroundColor: SETTINGS_THEME.border }}
                    />
                  )}
                </div>
              );
            })}
          </nav>

          <div
            className="mt-auto px-2.5 text-[10.5px]"
            style={{ color: SETTINGS_THEME.faint }}
          >
            DayNote
          </div>
        </aside>

        {/* Right Main Panel */}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <header
            data-tauri-drag-region
            className="flex h-[52px] shrink-0 items-center justify-between pl-6 pr-3.5"
          >
            <h2
              data-tauri-drag-region
              className="truncate text-[16px] font-semibold tracking-tight"
            >
              {t(activeNav.labelKey)}
            </h2>
            <Tooltip content={t("common.close")} shortcut="Esc" align="end">
              <button
                type="button"
                aria-label={t("common.close")}
                onClick={closeWindow}
                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition hover:bg-black/8"
                style={{ color: SETTINGS_THEME.muted }}
              >
                <X className="h-4 w-4" />
              </button>
            </Tooltip>
          </header>

          <main className={`min-h-0 flex-1 px-6 pb-6 ${SCROLLABLE_CLASS}`}>
            {!settings ? (
              <div
                className="flex h-full items-center justify-center text-xs"
                style={{ color: SETTINGS_THEME.muted }}
              >
                {loadError
                  ? t("settings.loadFailed", { error: loadError })
                  : t("settings.loading")}
              </div>
            ) : (
              <>
                {settings.corruptSettingsNotice && (
                  <div
                    role="alert"
                    className="mb-4 flex items-start gap-2 rounded-xl border border-amber-300/80 bg-amber-50/90 px-3.5 py-2.5 text-xs leading-relaxed text-amber-900"
                  >
                    <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
                    <span>{settings.corruptSettingsNotice}</span>
                  </div>
                )}

                {activeSection === "account" && (
                  <AccountSettingsPanel
                    sync={syncSnapshot}
                    onSyncChange={setSyncSnapshot}
                    onNavigateGeneral={() => handleSelectSection("general")}
                    isFirstRunOnboarding={isFirstRunOnboarding}
                  />
                )}

                {activeSection === "mcp" && (
                  <McpSettingsPanel
                    sync={syncSnapshot}
                    onSyncChange={setSyncSnapshot}
                    onNavigateAccount={() => handleSelectSection("account")}
                  />
                )}

                {activeSection === "general" && (
                  <GeneralSettingsPanel
                    settings={settings}
                    onSettingsChange={setSettings}
                  />
                )}

                {activeSection === "note" && (
                  <NoteSettingsPanel
                    settings={settings}
                    onSettingsChange={setSettings}
                  />
                )}

                {activeSection === "dock" && (
                  <DockSettingsPanel
                    settings={settings}
                    onSettingsChange={setSettings}
                  />
                )}

                {activeSection === "keys" && (
                  <KeysSettingsPanel
                    settings={settings}
                    onSettingsChange={setSettings}
                    onRecordingChange={setIsRecordingShortcut}
                  />
                )}

                {activeSection === "about" && (
                  <AboutSettingsPanel
                    settings={settings}
                    onSettingsChange={setSettings}
                    updateStatus={updateStatus}
                    onModalOpenChange={setIsSubModalOpen}
                  />
                )}
              </>
            )}
          </main>
        </div>
      </div>
    </Win10FrameWrapper>
  );
}
