import {
  AlertTriangle,
  ArrowUpCircle,
  BookOpen,
  Check,
  Copy,
  Download,
  ExternalLink,
  Folder,
  Info,
  Keyboard,
  Loader2,
  PanelRightClose,
  RotateCcw,
  RotateCw,
  Settings as SettingsIcon,
  Sparkles,
  StickyNote,
  Store,
  User,
  X,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  cheatsheetBridge,
  noteBridge,
  settingsBridge,
  syncBridge,
  trayBridge,
  updaterBridge,
} from "../lib/bridge";
import type { SyncSnapshot } from "../types/sync";
import {
  isUpdateVersionSkipped,
  shouldShowAboutUpdateDot,
  type UpdateStatusPayload,
} from "../types/updater";
import { AccountSettingsPanel } from "./AccountSettingsPanel";
import { MarkdownFileAssocCard } from "./MarkdownFileAssocCard";
import { McpSettingsPanel } from "./McpSettingsPanel";
import { UnreferencedAssetsPanel } from "./UnreferencedAssetsPanel";
import { getNoteColorLabel, setLocale, useI18n, type TranslationKey } from "../lib/i18n";
import { keyboardEventToAccelerator } from "../lib/shortcutRecorder";
import { shouldShowSettingsAccountDot } from "../lib/syncAlert";
import {
  isWin10CssFrame,
  useRevealUtilityWindow,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { NOTE_COLORS, NOTE_THEMES, type NoteColor } from "../types/note";
import {
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_DOCK_STRIP_WIDTH,
  DEFAULT_DOCUMENT_FONT_SIZE,
  DEFAULT_NOTE_FONT_SIZE,
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MAX_DOCK_STRIP_WIDTH,
  MAX_DOCUMENT_FONT_SIZE,
  MAX_NOTE_FONT_SIZE,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
  MIN_DOCK_STRIP_WIDTH,
  MIN_DOCUMENT_FONT_SIZE,
  MIN_NOTE_FONT_SIZE,
  type DirectorySwitchMode,
  type DockHideMode,
  type AppLanguage,
  type NewNoteMode,
  type SettingsSnapshot,
  type ShortcutAction,
  type ShortcutRegistrationStatus,
  type UnreadableFile,
} from "../types/settings";
import { AppIcon } from "./AppIcon";
import { Tooltip } from "./Tooltip";

const THEME = {
  background: "#FCF6CE",
  sidebar: "#F5EDC0",
  border: "#E7DDB0",
  borderStrong: "#DCCF9C",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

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

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50";

const GHOST_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg px-2.5 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-45";

const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";
const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: THEME.border,
} as const;

const GITHUB_URL = "https://github.com/daybreakerx/DayNote";
const STORE_URL = "https://apps.microsoft.com/detail/9P3XSNWM5Q2J";
const WINGET_CMD = "winget install Daybreaker.DayNote";
const SCOOP_PREVIEW_CMD = "scoop install daynote/daynote";
const SCOOP_FULL_CMD =
  "scoop bucket add daynote https://github.com/daybreakerx/DayNote\nscoop install daynote/daynote";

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

interface PendingDirectoryChange {
  kind: "change" | "reset";
  targetDir: string;
}

interface DirectoryFeedback {
  type: "success" | "error";
  message: string;
}

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

function formatCheckedClock(iso: string | null | undefined): string | null {
  if (!iso) return null;
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return null;
  const hours = String(parsed.getHours()).padStart(2, "0");
  const minutes = String(parsed.getMinutes()).padStart(2, "0");
  return `${hours}:${minutes}`;
}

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
            <span className="text-[9.5px]" style={{ color: THEME.faint }}>
              +
            </span>
          )}
          <kbd
            className={`inline-flex items-center rounded border border-b-2 font-mono font-medium leading-none whitespace-nowrap ${
              compact ? "h-[18px] px-1.5 text-[10px]" : "h-[18px] px-1.5 text-[10px]"
            }`}
            style={{
              backgroundColor: "#FFFDF0",
              borderColor: THEME.borderStrong,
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

export function SettingsWindow() {
  const { locale, t } = useI18n();
  const [languageSaving, setLanguageSaving] = useState(false);
  const [languageError, setLanguageError] = useState<string | null>(null);
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [activeSection, setActiveSection] = useState<SettingsSectionId>(() => {
    if (typeof window === "undefined") return "general";
    const param = new URLSearchParams(window.location.search).get("section");
    if (
      param === "account" ||
      param === "mcp" ||
      param === "general" ||
      param === "note" ||
      param === "dock" ||
      param === "keys" ||
      param === "about"
    ) {
      return param;
    }
    return "general";
  });
  const [settings, setSettings] = useState<SettingsSnapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  useRevealUtilityWindow(settings !== null || loadError !== null);

  const [pendingDirChange, setPendingDirChange] =
    useState<PendingDirectoryChange | null>(null);
  const [dirBusy, setDirBusy] = useState(false);
  const [dirFeedback, setDirFeedback] = useState<DirectoryFeedback | null>(
    null
  );

  const [autostartBusy, setAutostartBusy] = useState(false);
  const [autostartError, setAutostartError] = useState<string | null>(null);

  const [notePrefsBusy, setNotePrefsBusy] = useState(false);
  const [notePrefsError, setNotePrefsError] = useState<string | null>(null);

  const [dockModeBusy, setDockModeBusy] = useState(false);
  const [dockModeError, setDockModeError] = useState<string | null>(null);

  const [dockStripWidthDraft, setDockStripWidthDraft] = useState<number>(
    DEFAULT_DOCK_STRIP_WIDTH
  );
  const [dockStripWidthError, setDockStripWidthError] = useState<string | null>(
    null
  );

  const [dockPeekDraft, setDockPeekDraft] = useState<number>(
    DEFAULT_DOCK_PEEK_WIDTH
  );
  const [dockPeekError, setDockPeekError] = useState<string | null>(null);

  const [dockHandleLengthDraft, setDockHandleLengthDraft] = useState<number>(
    DEFAULT_DOCK_HANDLE_LENGTH
  );
  const [dockHandleLengthError, setDockHandleLengthError] = useState<
    string | null
  >(null);

  const [noteFontSizeDraft, setNoteFontSizeDraft] = useState<number>(
    DEFAULT_NOTE_FONT_SIZE
  );
  const [noteFontSizeError, setNoteFontSizeError] = useState<string | null>(
    null
  );
  const [documentFontSizeDraft, setDocumentFontSizeDraft] = useState<number>(
    DEFAULT_DOCUMENT_FONT_SIZE
  );
  const [documentFontSizeError, setDocumentFontSizeError] = useState<
    string | null
  >(null);

  const [recordingAction, setRecordingAction] =
    useState<ShortcutAction | null>(null);
  const [shortcutError, setShortcutError] = useState<{
    action: ShortcutAction;
    message: string;
  } | null>(null);
  const [appliedAction, setAppliedAction] = useState<ShortcutAction | null>(
    null
  );

  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatusPayload | null>(
    null
  );
  const [updatePrefsBusy, setUpdatePrefsBusy] = useState(false);
  const [updatePrefsError, setUpdatePrefsError] = useState<string | null>(null);
  const [aboutError, setAboutError] = useState<string | null>(null);
  const [copiedPkgKey, setCopiedPkgKey] = useState<"winget" | "scoop" | null>(
    null
  );
  const [syncSnapshot, setSyncSnapshot] = useState<SyncSnapshot | null>(null);
  const [unreadableFiles, setUnreadableFiles] = useState<UnreadableFile[]>([]);

  const mountedRef = useRef(true);
  const settingsRef = useRef<SettingsSnapshot | null>(null);
  const recordingActionRef = useRef<ShortcutAction | null>(null);
  const requestTokenRef = useRef(0);
  const appliedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const copiedPkgTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dockStripWidthTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const dockStripWidthSeqRef = useRef(0);
  const dockPeekTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dockPeekSeqRef = useRef(0);
  const dockHandleLengthTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const dockHandleLengthSeqRef = useRef(0);
  const noteFontSizeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const noteFontSizeSeqRef = useRef(0);
  const documentFontSizeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const documentFontSizeSeqRef = useRef(0);

  const updateSettings = useCallback((next: SettingsSnapshot) => {
    settingsRef.current = next;
    setSettings(next);
    if (
      typeof next.dockStripWidth === "number" &&
      dockStripWidthTimerRef.current === null
    ) {
      setDockStripWidthDraft(next.dockStripWidth);
    }
    if (
      typeof next.dockPeekWidth === "number" &&
      dockPeekTimerRef.current === null
    ) {
      setDockPeekDraft(next.dockPeekWidth);
    }
    if (
      typeof next.dockHandleLength === "number" &&
      dockHandleLengthTimerRef.current === null
    ) {
      setDockHandleLengthDraft(next.dockHandleLength);
    }
    if (
      typeof next.noteFontSize === "number" &&
      noteFontSizeTimerRef.current === null
    ) {
      setNoteFontSizeDraft(next.noteFontSize);
    }
    if (
      typeof next.documentFontSize === "number" &&
      documentFontSizeTimerRef.current === null
    ) {
      setDocumentFontSizeDraft(next.documentFontSize);
    }
  }, []);

  const closeWindow = useCallback(() => {
    fireAndForget(settingsBridge.closeWindow());
  }, []);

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

  const handleCopyPkgCmd = useCallback(
    (key: "winget" | "scoop", cmd: string) => {
      void navigator.clipboard?.writeText(cmd).catch(() => {});
      setCopiedPkgKey(key);
      if (copiedPkgTimerRef.current) {
        clearTimeout(copiedPkgTimerRef.current);
      }
      copiedPkgTimerRef.current = setTimeout(() => {
        copiedPkgTimerRef.current = null;
        if (mountedRef.current) setCopiedPkgKey(null);
      }, 1500);
    },
    []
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
      if (copiedPkgTimerRef.current) {
        clearTimeout(copiedPkgTimerRef.current);
        copiedPkgTimerRef.current = null;
      }
      if (dockStripWidthTimerRef.current) {
        clearTimeout(dockStripWidthTimerRef.current);
        dockStripWidthTimerRef.current = null;
      }
      if (dockPeekTimerRef.current) {
        clearTimeout(dockPeekTimerRef.current);
        dockPeekTimerRef.current = null;
      }
      if (dockHandleLengthTimerRef.current) {
        clearTimeout(dockHandleLengthTimerRef.current);
        dockHandleLengthTimerRef.current = null;
      }
      if (noteFontSizeTimerRef.current) {
        clearTimeout(noteFontSizeTimerRef.current);
        noteFontSizeTimerRef.current = null;
      }
      if (documentFontSizeTimerRef.current) {
        clearTimeout(documentFontSizeTimerRef.current);
        documentFontSizeTimerRef.current = null;
      }
    };
  }, []);

  // Subscribe to cloud sync snapshot updates & deep-link section selection.
  useEffect(() => {
    let active = true;
    let unlistenSync: (() => void) | undefined;
    let unlistenSection: (() => void) | undefined;

    fireAndForget(
      syncBridge.subscribeSyncChanged((snap) => {
        if (active && snap) setSyncSnapshot(snap);
      }).then((fn) => {
        if (active) unlistenSync = fn;
        else fn();
      })
    );

    fireAndForget(
      syncBridge.subscribeSettingsSection((section) => {
        if (!active) return;
        if (
          section === "account" ||
          section === "mcp" ||
          section === "general" ||
          section === "note" ||
          section === "dock" ||
          section === "keys" ||
          section === "about"
        ) {
          setActiveSection(section);
        }
      }).then((fn) => {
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
          updateSettings(snapshot);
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
          if (!updatedByEvent) updateSettings(snapshot);
        },
        (error) => {
          if (!active || updatedByEvent) return;
          setLoadError(getErrorMessage(error));
        }
      )
    );

    if (typeof settingsBridge.getUnreadableFiles === "function") {
      fireAndForget(
        Promise.resolve(settingsBridge.getUnreadableFiles()).then((files) => {
          if (active && Array.isArray(files)) {
            setUnreadableFiles(files);
          }
        })
      );
    }

    return () => {
      active = false;
      unlisten?.();
    };
  }, [updateSettings]);

  // Refresh unreadable-file diagnostics whenever the notes directory changes or window regains focus.
  const currentNotesDir = settings?.notesDir ?? null;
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

  // Escape closes the settings window only when not recording a shortcut.
  useEffect(() => {
    if (recordingAction !== null) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeWindow();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeWindow, recordingAction]);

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
          updateSettings(updated);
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
  }, [recordingAction, showAppliedBadge, updateSettings, t]);

  const handleSelectSection = (nextSection: SettingsSectionId) => {
    if (recordingActionRef.current !== null) {
      requestTokenRef.current += 1;
      recordingActionRef.current = null;
      setRecordingAction(null);
      setShortcutError(null);
    }
    setActiveSection(nextSection);
  };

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
        updateSettings(updated);
        setShortcutError(null);
        showAppliedBadge(action);
      } catch (error) {
        if (!mountedRef.current || token !== requestTokenRef.current) return;
        setShortcutError({ action, message: getErrorMessage(error) });
      }
    },
    [showAppliedBadge, updateSettings]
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

  const handleConfirmDirectoryChange = async (
    mode: DirectorySwitchMode
  ) => {
    const pending = pendingDirChange;
    if (!pending || dirBusy) return;
    setDirBusy(true);
    setDirFeedback(null);
    try {
      const updated =
        pending.kind === "reset"
          ? await settingsBridge.resetNotesDirectory(mode)
          : await settingsBridge.changeNotesDirectory(
              pending.targetDir,
              mode
            );
      if (!mountedRef.current) return;
      updateSettings(updated);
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
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setAutostartError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setAutostartBusy(false);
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
      updateSettings(next);
      setLocale(next.resolvedLanguage);
    } catch (error) {
      if (!mountedRef.current) return;
      setLanguageError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setLanguageSaving(false);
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

  const handleSelectDefaultColor = async (color: NoteColor) => {
    const current = settingsRef.current;
    if (!current || notePrefsBusy || current.defaultNoteColor === color) return;
    setNotePrefsBusy(true);
    setNotePrefsError(null);
    try {
      const updated = await settingsBridge.updateDefaultNoteColor(color);
      if (!mountedRef.current) return;
      updateSettings(updated);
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
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setNotePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setNotePrefsBusy(false);
    }
  };

  const handleSelectDockHideMode = async (mode: DockHideMode) => {
    const current = settingsRef.current;
    if (!current || dockModeBusy || current.dockHideMode === mode) return;
    setDockModeBusy(true);
    setDockModeError(null);
    try {
      const updated = await settingsBridge.updateDockHideMode(mode);
      if (!mountedRef.current) return;
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setDockModeError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setDockModeBusy(false);
    }
  };

  const commitDockStripWidth = useCallback(
    async (width: number) => {
      const seq = ++dockStripWidthSeqRef.current;
      try {
        setDockStripWidthError(null);
        const updated = await settingsBridge.updateDockStripWidth(width);
        if (!mountedRef.current || seq !== dockStripWidthSeqRef.current) return;
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== dockStripWidthSeqRef.current) return;
        setDockStripWidthError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleDockStripWidthInput = (nextWidth: number) => {
    setDockStripWidthDraft(nextWidth);
    if (dockStripWidthTimerRef.current) {
      clearTimeout(dockStripWidthTimerRef.current);
    }
    dockStripWidthTimerRef.current = setTimeout(() => {
      dockStripWidthTimerRef.current = null;
      void commitDockStripWidth(nextWidth);
    }, 80);
  };

  const commitDockPeekWidth = useCallback(
    async (width: number) => {
      const seq = ++dockPeekSeqRef.current;
      try {
        setDockPeekError(null);
        const updated = await settingsBridge.updateDockPeekWidth(width);
        if (!mountedRef.current || seq !== dockPeekSeqRef.current) return;
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== dockPeekSeqRef.current) return;
        setDockPeekError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleDockPeekInput = (nextWidth: number) => {
    setDockPeekDraft(nextWidth);
    if (dockPeekTimerRef.current) {
      clearTimeout(dockPeekTimerRef.current);
    }
    dockPeekTimerRef.current = setTimeout(() => {
      dockPeekTimerRef.current = null;
      void commitDockPeekWidth(nextWidth);
    }, 80);
  };

  const commitDockHandleLength = useCallback(
    async (length: number) => {
      const seq = ++dockHandleLengthSeqRef.current;
      try {
        setDockHandleLengthError(null);
        const updated = await settingsBridge.updateDockHandleLength(length);
        if (!mountedRef.current || seq !== dockHandleLengthSeqRef.current) {
          return;
        }
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== dockHandleLengthSeqRef.current) {
          return;
        }
        setDockHandleLengthError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleDockHandleLengthInput = (nextLength: number) => {
    setDockHandleLengthDraft(nextLength);
    if (dockHandleLengthTimerRef.current) {
      clearTimeout(dockHandleLengthTimerRef.current);
    }
    dockHandleLengthTimerRef.current = setTimeout(() => {
      dockHandleLengthTimerRef.current = null;
      void commitDockHandleLength(nextLength);
    }, 80);
  };

  const commitNoteFontSize = useCallback(
    async (size: number) => {
      const seq = ++noteFontSizeSeqRef.current;
      try {
        setNoteFontSizeError(null);
        const updated = await settingsBridge.updateNoteFontSize(size);
        if (!mountedRef.current || seq !== noteFontSizeSeqRef.current) return;
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== noteFontSizeSeqRef.current) return;
        setNoteFontSizeError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleNoteFontSizeInput = (nextSize: number) => {
    setNoteFontSizeDraft(nextSize);
    if (noteFontSizeTimerRef.current) {
      clearTimeout(noteFontSizeTimerRef.current);
    }
    noteFontSizeTimerRef.current = setTimeout(() => {
      noteFontSizeTimerRef.current = null;
      void commitNoteFontSize(nextSize);
    }, 80);
  };

  const commitDocumentFontSize = useCallback(
    async (size: number) => {
      const seq = ++documentFontSizeSeqRef.current;
      try {
        setDocumentFontSizeError(null);
        const updated = await settingsBridge.updateDocumentFontSize(size);
        if (!mountedRef.current || seq !== documentFontSizeSeqRef.current) {
          return;
        }
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== documentFontSizeSeqRef.current) {
          return;
        }
        setDocumentFontSizeError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleDocumentFontSizeInput = (nextSize: number) => {
    setDocumentFontSizeDraft(nextSize);
    if (documentFontSizeTimerRef.current) {
      clearTimeout(documentFontSizeTimerRef.current);
    }
    documentFontSizeTimerRef.current = setTimeout(() => {
      documentFontSizeTimerRef.current = null;
      void commitDocumentFontSize(nextSize);
    }, 80);
  };

  const handleCheckUpdates = async () => {
    if (checkingUpdates) return;
    setCheckingUpdates(true);
    setAboutError(null);
    try {
      await trayBridge.checkUpdates();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setCheckingUpdates(false);
    }
  };

  const handleOpenUpdaterWindow = async () => {
    setAboutError(null);
    try {
      await updaterBridge.openWindow();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    }
  };

  const handleInstallReadyUpdate = async () => {
    if (installingUpdate) return;
    setInstallingUpdate(true);
    setAboutError(null);
    try {
      await updaterBridge.installReadyUpdate();
    } catch (error) {
      if (!mountedRef.current) return;
      setAboutError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setInstallingUpdate(false);
    }
  };

  const handleToggleAutoCheckUpdates = async () => {
    const current = settingsRef.current;
    if (!current || updatePrefsBusy) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.setAutoCheckUpdates(
        !current.autoCheckUpdates
      );
      if (!mountedRef.current) return;
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleToggleAutoDownloadUpdates = async () => {
    const current = settingsRef.current;
    if (!current || updatePrefsBusy || !current.autoCheckUpdates) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.setAutoDownloadUpdates(
        !current.autoDownloadUpdates
      );
      if (!mountedRef.current) return;
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleClearSkippedVersion = async () => {
    if (updatePrefsBusy) return;
    setUpdatePrefsBusy(true);
    setUpdatePrefsError(null);
    try {
      const updated = await settingsBridge.skipUpdateVersion(null);
      if (!mountedRef.current) return;
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setUpdatePrefsError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setUpdatePrefsBusy(false);
    }
  };

  const handleOpenExternal = (url: string) => {
    fireAndForget(noteBridge.openExternalUrl(url));
  };

  const activeNav =
    SIDEBAR_ITEMS.find((item) => item.id === activeSection) ?? SIDEBAR_ITEMS[0];

  const activeDockHideMode: DockHideMode =
    settings?.dockHideMode ?? DEFAULT_DOCK_HIDE_MODE;
  const previewHandles = useMemo(
    () => computePreviewHandles(dockHandleLengthDraft),
    [dockHandleLengthDraft]
  );
  const previewCornerRadius = Math.min(6, Math.max(2, dockPeekDraft));
  const previewStripCornerRadius = Math.min(
    8,
    Math.max(2, dockStripWidthDraft)
  );

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex h-full w-full overflow-hidden border select-none ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: THEME.background,
          color: THEME.text,
          borderColor: THEME.border,
        }}
      >
        {/* Left Sidebar */}
        <aside
          className="flex w-[180px] shrink-0 flex-col border-r px-2.5 pb-3 pt-3.5"
          style={{
            backgroundColor: THEME.sidebar,
            borderColor: THEME.border,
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
                          boxShadow: `0 1px 2px rgba(80, 62, 20, 0.10), 0 0 0 1px ${THEME.border}`,
                        }
                      : undefined
                  }
                >
                  <Icon
                    className="h-[15px] w-[15px] shrink-0"
                    style={{ color: isActive ? THEME.accent : "currentColor" }}
                  />
                  <span className="min-w-0 flex-1 truncate">{t(labelKey)}</span>
                  {showNavDot && (
                    <span
                      className="h-1.5 w-1.5 shrink-0 rounded-full"
                      style={{ backgroundColor: THEME.accent }}
                    />
                  )}
                </button>
                {dividerAfter && (
                  <div
                    className="mx-2 my-1.5 h-px opacity-75"
                    style={{ backgroundColor: THEME.border }}
                  />
                )}
              </div>
            );
          })}
        </nav>

        <div
          className="mt-auto px-2.5 text-[10.5px]"
          style={{ color: THEME.faint }}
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
              style={{ color: THEME.muted }}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>
        </header>

        <main className={`min-h-0 flex-1 px-6 pb-6 ${SCROLLABLE_CLASS}`}>
          {!settings ? (
            <div
              className="flex h-full items-center justify-center text-xs"
              style={{ color: THEME.muted }}
            >
              {loadError ? t("settings.loadFailed", { error: loadError }) : t("settings.loading")}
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
                <div>
                  <div className={GROUP_TITLE_CLASS}>{t("settings.general.storageGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex flex-col gap-2.5 p-3.5">
                      <div>
                        <div className="text-[13px] font-semibold">
                          {t("settings.general.notesDir")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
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
                          borderColor: THEME.border,
                          color: "#4B4535",
                        }}
                      >
                        <Folder
                          className="mt-0.5 h-3.5 w-3.5 shrink-0"
                          style={{ color: THEME.muted }}
                        />
                        <span className="min-w-0 flex-1">
                          {settings.notesDir}
                        </span>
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
                            borderColor: THEME.border,
                          }}
                        >
                          <div className="text-[11.5px] font-semibold">
                            {t("settings.general.dirSwitchTitle")}
                          </div>
                          <div
                            className="mt-1 font-mono text-[11px] break-all"
                            style={{ color: THEME.muted }}
                          >
                            {pendingDirChange.targetDir}
                          </div>
                          <div className="mt-2.5 flex flex-col gap-1.5">
                            <button
                              type="button"
                              className={`${PRIMARY_BUTTON_CLASS} h-8 w-full`}
                              disabled={dirBusy}
                              onClick={() =>
                                void handleConfirmDirectoryChange("migrate")
                              }
                            >
                              {t("settings.general.migrateNotes")}
                            </button>
                            <div>
                              <button
                                type="button"
                                className={`${SECONDARY_BUTTON_CLASS} h-8 w-full`}
                                disabled={dirBusy}
                                onClick={() =>
                                  void handleConfirmDirectoryChange(
                                    "switchOnly"
                                  )
                                }
                              >
                                {t("settings.general.switchOnly")}
                              </button>
                              <p
                                className="mt-1 text-center text-[10px] leading-snug"
                                style={{ color: THEME.muted }}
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
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="p-3.5">
                      <div className="flex items-center justify-between gap-3.5">
                        <div className="min-w-0 flex-1">
                          <div className="text-[13px] font-semibold">
                            {t("settings.general.autostart")}
                          </div>
                          <p
                            className="mt-0.5 text-[11.5px] leading-relaxed"
                            style={{ color: THEME.muted }}
                          >
                            {t("settings.general.autostartDesc")}
                          </p>
                        </div>
                        <button
                          type="button"
                          role="switch"
                          aria-checked={settings.autostartEnabled}
                          aria-label={t("settings.general.autostart")}
                          disabled={
                            autostartBusy || !settings.autostartSupported
                          }
                          onClick={() => void handleToggleAutostart()}
                          className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
                          style={{
                            backgroundColor: settings.autostartEnabled
                              ? THEME.accent
                              : "rgba(80, 62, 20, 0.16)",
                          }}
                        >
                          <span
                            className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                            style={{
                              transform: settings.autostartEnabled
                                ? "translateX(16px)"
                                : "translateX(2px)",
                            }}
                          />
                        </button>
                      </div>

                      {settings.autostartNote && (
                        <div
                          className="mt-2.5 rounded-lg border px-2.5 py-2"
                          style={{
                            backgroundColor: "rgba(255, 255, 255, 0.45)",
                            borderColor: THEME.border,
                          }}
                        >
                          <p
                            className="text-[11px] leading-relaxed"
                            style={{ color: THEME.muted }}
                          >
                            {settings.autostartNote}
                          </p>
                          {settings.autostartMode === "msix" && (
                            <button
                              type="button"
                              className={`${SECONDARY_BUTTON_CLASS} mt-1.5`}
                              onClick={() =>
                                void handleOpenSystemStartupSettings()
                              }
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

                  <div className={GROUP_TITLE_CLASS}>
                    {t("settings.general.languageGroup")}
                  </div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.general.language")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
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
                          borderColor: THEME.border,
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
                        style={{ borderColor: THEME.border }}
                      >
                        {languageError}
                      </div>
                    )}
                  </section>
                </div>
              )}

              {activeSection === "note" && (
                <div>
                  <div className={GROUP_TITLE_CLASS}>{t("settings.note.newNoteGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    {/* Default note color */}
                    <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.note.defaultColor")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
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
                          const isSelected =
                            settings.defaultNoteColor === color;
                          return (
                            <Tooltip key={color} content={getNoteColorLabel(color, locale)}>
                              <button
                                type="button"
                                role="radio"
                                aria-checked={isSelected}
                                aria-label={t("settings.note.defaultColorOptionAria", { color: getNoteColorLabel(color, locale) })}
                                disabled={notePrefsBusy}
                                onClick={() =>
                                  void handleSelectDefaultColor(color)
                                }
                                className="h-[22px] w-[22px] rounded-full transition-transform hover:scale-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60"
                                style={{
                                  backgroundColor: theme.swatch,
                                  boxShadow: isSelected
                                    ? `inset 0 0 0 1px rgba(0, 0, 0, 0.10), 0 0 0 2px ${THEME.background}, 0 0 0 3.5px ${THEME.text}`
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
                      style={{ borderColor: THEME.border }}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.note.plusMode")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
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
                              onClick={() =>
                                void handleSelectNewNoteMode(value)
                              }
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
                          borderColor: THEME.border,
                          backgroundColor: "rgba(220, 38, 38, 0.06)",
                        }}
                      >
                        {notePrefsError}
                      </div>
                    )}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>{t("settings.note.fontGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    {/* Sticky note font size */}
                    <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.note.noteFontSize")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
                        >
                          {t("settings.note.noteFontSizeDesc", {
                            min: MIN_NOTE_FONT_SIZE,
                            max: MAX_NOTE_FONT_SIZE,
                          })}
                        </p>
                      </div>
                      <div className="flex w-[224px] shrink-0 items-center gap-2">
                        <input
                          type="range"
                          aria-label={t("settings.note.noteFontSize")}
                          min={MIN_NOTE_FONT_SIZE}
                          max={MAX_NOTE_FONT_SIZE}
                          step={1}
                          value={noteFontSizeDraft}
                          onChange={(e) =>
                            handleNoteFontSizeInput(Number(e.target.value))
                          }
                          className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
                        />
                        <span
                          className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(255, 255, 255, 0.60)",
                            borderColor: THEME.border,
                            color: THEME.text,
                          }}
                        >
                          {noteFontSizeDraft}px
                        </span>
                        <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
                          {noteFontSizeDraft !== DEFAULT_NOTE_FONT_SIZE && (
                            <Tooltip content={t("common.resetDefault")}>
                              <button
                                type="button"
                                aria-label={t("settings.note.resetNoteFontSize")}
                                onClick={() => {
                                  if (noteFontSizeTimerRef.current) {
                                    clearTimeout(noteFontSizeTimerRef.current);
                                    noteFontSizeTimerRef.current = null;
                                  }
                                  setNoteFontSizeDraft(DEFAULT_NOTE_FONT_SIZE);
                                  void commitNoteFontSize(
                                    DEFAULT_NOTE_FONT_SIZE
                                  );
                                }}
                                className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                                style={{ color: THEME.muted }}
                              >
                                <RotateCcw className="h-3.5 w-3.5" />
                              </button>
                            </Tooltip>
                          )}
                        </span>
                      </div>
                    </div>

                    {noteFontSizeError && (
                      <div
                        className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                        style={{
                          borderColor: THEME.border,
                          backgroundColor: "rgba(220, 38, 38, 0.06)",
                        }}
                      >
                        {noteFontSizeError}
                      </div>
                    )}

                    {/* Standalone Markdown document font size */}
                    <div
                      className="flex items-center justify-between gap-4 border-t px-3.5 py-3"
                      style={{ borderColor: THEME.border }}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.note.documentFontSize")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
                        >
                          {t("settings.note.documentFontSizeDesc", {
                            min: MIN_DOCUMENT_FONT_SIZE,
                            max: MAX_DOCUMENT_FONT_SIZE,
                          })}
                        </p>
                      </div>
                      <div className="flex w-[224px] shrink-0 items-center gap-2">
                        <input
                          type="range"
                          aria-label={t("settings.note.documentFontSize")}
                          min={MIN_DOCUMENT_FONT_SIZE}
                          max={MAX_DOCUMENT_FONT_SIZE}
                          step={1}
                          value={documentFontSizeDraft}
                          onChange={(e) =>
                            handleDocumentFontSizeInput(Number(e.target.value))
                          }
                          className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
                        />
                        <span
                          className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(255, 255, 255, 0.60)",
                            borderColor: THEME.border,
                            color: THEME.text,
                          }}
                        >
                          {documentFontSizeDraft}px
                        </span>
                        <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
                          {documentFontSizeDraft !==
                            DEFAULT_DOCUMENT_FONT_SIZE && (
                            <Tooltip content={t("common.resetDefault")}>
                              <button
                                type="button"
                                aria-label={t(
                                  "settings.note.resetDocumentFontSize"
                                )}
                                onClick={() => {
                                  if (documentFontSizeTimerRef.current) {
                                    clearTimeout(
                                      documentFontSizeTimerRef.current
                                    );
                                    documentFontSizeTimerRef.current = null;
                                  }
                                  setDocumentFontSizeDraft(
                                    DEFAULT_DOCUMENT_FONT_SIZE
                                  );
                                  void commitDocumentFontSize(
                                    DEFAULT_DOCUMENT_FONT_SIZE
                                  );
                                }}
                                className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                                style={{ color: THEME.muted }}
                              >
                                <RotateCcw className="h-3.5 w-3.5" />
                              </button>
                            </Tooltip>
                          )}
                        </span>
                      </div>
                    </div>

                    {documentFontSizeError && (
                      <div
                        className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                        style={{
                          borderColor: THEME.border,
                          backgroundColor: "rgba(220, 38, 38, 0.06)",
                        }}
                      >
                        {documentFontSizeError}
                      </div>
                    )}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>{t("settings.note.tabsGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="px-3.5 py-3">
                      <div className="text-[13px] font-semibold">
                        {t("settings.note.tabsTitle")}
                      </div>
                      <p
                        className="mt-0.5 text-[11.5px] leading-relaxed"
                        style={{ color: THEME.muted }}
                      >
                        {t("settings.note.tabsDesc")}
                      </p>
                    </div>
                  </section>
                </div>
              )}

              {activeSection === "dock" && (
                <div>
                  <div className={GROUP_TITLE_CLASS}>{t("settings.dock.styleGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.dock.hideStyle")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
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
                          borderColor: THEME.border,
                          backgroundColor: "rgba(220, 38, 38, 0.06)",
                        }}
                      >
                        {dockModeError}
                      </div>
                    )}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>{t("settings.dock.previewGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="px-3.5 pb-3.5 pt-3">
                      <div
                        className="mb-2 flex items-center justify-between gap-2 text-[11px]"
                        style={{ color: THEME.muted }}
                      >
                        <span>
                          {activeDockHideMode === "strip"
                            ? t("settings.dock.previewStrip")
                            : t("settings.dock.previewTag")}
                        </span>
                        <span className="shrink-0">
                          {activeDockHideMode === "strip"
                            ? t("settings.dock.previewStripWidth", { width: dockStripWidthDraft })
                            : t("settings.dock.previewMultiColor")}
                        </span>
                      </div>

                      <div
                        role="img"
                        className="relative h-[148px] w-full overflow-hidden rounded-lg"
                        style={{
                          background:
                            "linear-gradient(135deg, #D7DEE6, #E9E1D3)",
                          boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.07)",
                        }}
                        aria-label={t("settings.dock.previewAria")}
                      >
                        {activeDockHideMode === "strip" ? (
                          <div
                            className="absolute right-0 top-1/2 h-[104px] -translate-y-1/2 overflow-hidden transition-[width] duration-150"
                            style={{
                              width: `${dockStripWidthDraft}px`,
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
                                width: `${dockPeekDraft}px`,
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
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    {activeDockHideMode === "strip" ? (
                      <>
                        <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                          <div className="min-w-0 flex-1">
                            <div className="text-[13px] font-semibold">
                              {t("settings.dock.stripWidth")}
                            </div>
                            <p
                              className="mt-0.5 text-[11.5px] leading-relaxed"
                              style={{ color: THEME.muted }}
                            >
                              {t("settings.dock.stripWidthDesc", { min: MIN_DOCK_STRIP_WIDTH, max: MAX_DOCK_STRIP_WIDTH })}
                            </p>
                          </div>
                          <div className="flex w-[224px] shrink-0 items-center gap-2">
                            <input
                              type="range"
                              aria-label={t("settings.dock.stripWidth")}
                              min={MIN_DOCK_STRIP_WIDTH}
                              max={MAX_DOCK_STRIP_WIDTH}
                              step={1}
                              value={dockStripWidthDraft}
                              onChange={(e) =>
                                handleDockStripWidthInput(Number(e.target.value))
                              }
                              className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
                            />
                            <span
                              className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
                              style={{
                                backgroundColor: "rgba(255, 255, 255, 0.60)",
                                borderColor: THEME.border,
                                color: THEME.text,
                              }}
                            >
                              {dockStripWidthDraft}px
                            </span>
                            <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
                              {dockStripWidthDraft !==
                                DEFAULT_DOCK_STRIP_WIDTH && (
                                <Tooltip content={t("common.resetDefault")}>
                                  <button
                                    type="button"
                                    aria-label={t("settings.dock.resetStripWidth")}
                                    onClick={() => {
                                      if (dockStripWidthTimerRef.current) {
                                        clearTimeout(
                                          dockStripWidthTimerRef.current
                                        );
                                        dockStripWidthTimerRef.current = null;
                                      }
                                      setDockStripWidthDraft(
                                        DEFAULT_DOCK_STRIP_WIDTH
                                      );
                                      void commitDockStripWidth(
                                        DEFAULT_DOCK_STRIP_WIDTH
                                      );
                                    }}
                                    className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                                    style={{ color: THEME.muted }}
                                  >
                                    <RotateCcw className="h-3.5 w-3.5" />
                                  </button>
                                </Tooltip>
                              )}
                            </span>
                          </div>
                        </div>

                        {dockStripWidthError && (
                          <div
                            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                            style={{
                              borderColor: THEME.border,
                              backgroundColor: "rgba(220, 38, 38, 0.06)",
                            }}
                          >
                            {dockStripWidthError}
                          </div>
                        )}
                      </>
                    ) : (
                      <>
                        {/* Peek thickness */}
                        <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                          <div className="min-w-0 flex-1">
                            <div className="text-[13px] font-semibold">
                              {t("settings.dock.peekWidth")}
                            </div>
                            <p
                              className="mt-0.5 text-[11.5px] leading-relaxed"
                              style={{ color: THEME.muted }}
                            >
                              {t("settings.dock.peekWidthDesc", { min: MIN_DOCK_PEEK_WIDTH, max: MAX_DOCK_PEEK_WIDTH })}
                            </p>
                          </div>
                          <div className="flex w-[224px] shrink-0 items-center gap-2">
                            <input
                              type="range"
                              aria-label={t("settings.dock.peekWidth")}
                              min={MIN_DOCK_PEEK_WIDTH}
                              max={MAX_DOCK_PEEK_WIDTH}
                              step={1}
                              value={dockPeekDraft}
                              onChange={(e) =>
                                handleDockPeekInput(Number(e.target.value))
                              }
                              className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
                            />
                            <span
                              className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
                              style={{
                                backgroundColor: "rgba(255, 255, 255, 0.60)",
                                borderColor: THEME.border,
                                color: THEME.text,
                              }}
                            >
                              {dockPeekDraft}px
                            </span>
                            <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
                              {dockPeekDraft !== DEFAULT_DOCK_PEEK_WIDTH && (
                                <Tooltip content={t("common.resetDefault")}>
                                  <button
                                    type="button"
                                    aria-label={t("settings.dock.resetPeekWidth")}
                                    onClick={() => {
                                      if (dockPeekTimerRef.current) {
                                        clearTimeout(dockPeekTimerRef.current);
                                        dockPeekTimerRef.current = null;
                                      }
                                      setDockPeekDraft(DEFAULT_DOCK_PEEK_WIDTH);
                                      void commitDockPeekWidth(
                                        DEFAULT_DOCK_PEEK_WIDTH
                                      );
                                    }}
                                    className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                                    style={{ color: THEME.muted }}
                                  >
                                    <RotateCcw className="h-3.5 w-3.5" />
                                  </button>
                                </Tooltip>
                              )}
                            </span>
                          </div>
                        </div>

                        {dockPeekError && (
                          <div
                            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                            style={{
                              borderColor: THEME.border,
                              backgroundColor: "rgba(220, 38, 38, 0.06)",
                            }}
                          >
                            {dockPeekError}
                          </div>
                        )}

                        {/* Handle length */}
                        <div
                          className="flex items-center justify-between gap-4 border-t px-3.5 py-3"
                          style={{ borderColor: THEME.border }}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="text-[13px] font-semibold">
                              {t("settings.dock.handleLength")}
                            </div>
                            <p
                              className="mt-0.5 text-[11.5px] leading-relaxed"
                              style={{ color: THEME.muted }}
                            >
                              {t("settings.dock.handleLengthDesc", { min: MIN_DOCK_HANDLE_LENGTH, max: MAX_DOCK_HANDLE_LENGTH })}
                            </p>
                          </div>
                          <div className="flex w-[224px] shrink-0 items-center gap-2">
                            <input
                              type="range"
                              aria-label={t("settings.dock.handleLength")}
                              min={MIN_DOCK_HANDLE_LENGTH}
                              max={MAX_DOCK_HANDLE_LENGTH}
                              step={1}
                              value={dockHandleLengthDraft}
                              onChange={(e) =>
                                handleDockHandleLengthInput(
                                  Number(e.target.value)
                                )
                              }
                              className="h-1.5 min-w-0 flex-1 cursor-pointer accent-[#E8844E]"
                            />
                            <span
                              className="inline-flex h-6 w-11 shrink-0 items-center justify-center rounded-md border font-mono text-[11px] font-medium"
                              style={{
                                backgroundColor: "rgba(255, 255, 255, 0.60)",
                                borderColor: THEME.border,
                                color: THEME.text,
                              }}
                            >
                              {dockHandleLengthDraft}px
                            </span>
                            <span className="inline-flex h-6 w-6 shrink-0 items-center justify-center">
                              {dockHandleLengthDraft !==
                                DEFAULT_DOCK_HANDLE_LENGTH && (
                                <Tooltip content={t("common.resetDefault")}>
                                  <button
                                    type="button"
                                    aria-label={t("settings.dock.resetHandleLength")}
                                    onClick={() => {
                                      if (dockHandleLengthTimerRef.current) {
                                        clearTimeout(
                                          dockHandleLengthTimerRef.current
                                        );
                                        dockHandleLengthTimerRef.current = null;
                                      }
                                      setDockHandleLengthDraft(
                                        DEFAULT_DOCK_HANDLE_LENGTH
                                      );
                                      void commitDockHandleLength(
                                        DEFAULT_DOCK_HANDLE_LENGTH
                                      );
                                    }}
                                    className="flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-black/10"
                                    style={{ color: THEME.muted }}
                                  >
                                    <RotateCcw className="h-3.5 w-3.5" />
                                  </button>
                                </Tooltip>
                              )}
                            </span>
                          </div>
                        </div>

                        {dockHandleLengthError && (
                          <div
                            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                            style={{
                              borderColor: THEME.border,
                              backgroundColor: "rgba(220, 38, 38, 0.06)",
                            }}
                          >
                            {dockHandleLengthError}
                          </div>
                        )}
                      </>
                    )}
                  </section>
                </div>
              )}

              {activeSection === "keys" && (
                <div>
                  <div className={GROUP_TITLE_CLASS}>{t("settings.keys.globalGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    {(() => {
                      const showResetSlot = SHORTCUT_ROWS.some(
                        ({ action }) =>
                          Boolean(settings.shortcuts[action]) &&
                          settings.shortcuts[action] !==
                            DEFAULT_SHORTCUTS[action]
                      );

                      return SHORTCUT_ROWS.map(
                        ({ action, labelKey, statusKey }, index) => {
                          const value = settings.shortcuts[action];
                          const formatted = formatShortcutLabel(value);
                          const isRecording = recordingAction === action;
                          const rowError =
                            shortcutError?.action === action
                              ? shortcutError.message
                              : null;
                          const statusConflict =
                            settings.shortcutStatus?.[statusKey] ?? null;
                          const hasValue = Boolean(value);
                          const isDefault = value === DEFAULT_SHORTCUTS[action];

                          const clearBtn = (
                            <Tooltip content={t("settings.keys.clear")}>
                              <button
                                type="button"
                                aria-label={t("settings.keys.clear")}
                                onClick={() => handleClearShortcut(action)}
                                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                                style={{ color: THEME.muted }}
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
                                onClick={() =>
                                  handleRestoreDefaultShortcut(action)
                                }
                                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                                style={{ color: THEME.muted }}
                              >
                                <RotateCcw className="h-3.5 w-3.5" />
                              </button>
                            </Tooltip>
                          );

                          const emptySlot = (
                            <span
                              className="h-7 w-7 shrink-0"
                              aria-hidden="true"
                            />
                          );

                          return (
                            <div
                              key={action}
                              className={
                                index > 0
                                  ? "border-t px-3.5 py-2.5"
                                  : "px-3.5 py-2.5"
                              }
                              style={{ borderColor: THEME.border }}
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
                                        ? THEME.accent
                                        : THEME.borderStrong,
                                      color: isRecording
                                        ? THEME.accent
                                        : THEME.text,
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
                                      <span style={{ color: THEME.faint }}>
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
                                  <span className="break-all">
                                    {statusConflict}
                                  </span>
                                </div>
                              )}
                            </div>
                          );
                        }
                      );
                    })()}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>{t("settings.keys.inNoteGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex items-center justify-between gap-4 px-3.5 py-3">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-semibold">
                          {t("settings.keys.inNoteTitle")}
                        </div>
                        <p
                          className="mt-0.5 text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
                        >
                          {t("settings.keys.inNoteDesc")}
                        </p>
                      </div>
                      <button
                        type="button"
                        onClick={() =>
                          fireAndForget(cheatsheetBridge.openWindow())
                        }
                        className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                      >
                        <BookOpen className="h-3.5 w-3.5 shrink-0" />
                        <span>{t("settings.keys.openCheatSheet")}</span>
                      </button>
                    </div>
                  </section>
                </div>
              )}

              {activeSection === "about" && (() => {
                const isStoreManaged =
                  updateStatus?.status === "storeManaged" ||
                  settings.autostartMode === "msix";
                const checkedClock = formatCheckedClock(
                  updateStatus?.lastCheckedAt
                );
                const availableSkipped =
                  updateStatus?.status === "available" &&
                  isUpdateVersionSkipped(
                    updateStatus.version,
                    settings.skippedUpdateVersion
                  );

                const renderStatusBadge = () => {
                  if (!updateStatus) return null;
                  switch (updateStatus.status) {
                    case "checking":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(80, 62, 20, 0.06)",
                            color: THEME.muted,
                          }}
                        >
                          <Loader2 className="h-3 w-3 animate-spin" />
                          <span>{t("settings.about.checking")}</span>
                        </span>
                      );
                    case "upToDate":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(80, 62, 20, 0.06)",
                            color: THEME.muted,
                          }}
                        >
                          <span>
                            {checkedClock
                              ? `${t("settings.about.statusUpToDate")} · ${t("settings.about.lastChecked", { time: checkedClock })}`
                              : t("settings.about.statusUpToDate")}
                          </span>
                        </span>
                      );
                    case "idle":
                      return checkedClock ? (
                        <span
                          className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(80, 62, 20, 0.06)",
                            color: THEME.muted,
                          }}
                        >
                          {t("settings.about.lastChecked", {
                            time: checkedClock,
                          })}
                        </span>
                      ) : null;
                    case "storeManaged":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(80, 62, 20, 0.06)",
                            color: THEME.muted,
                          }}
                        >
                          <Store className="h-3 w-3 shrink-0" />
                          <span>{t("settings.about.statusStoreManaged")}</span>
                        </span>
                      );
                    case "available":
                      if (availableSkipped) {
                        return (
                          <span
                            className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
                            style={{
                              backgroundColor: "rgba(80, 62, 20, 0.06)",
                              color: THEME.muted,
                            }}
                          >
                            {t("settings.about.statusSkipped", {
                              version: updateStatus.version,
                            })}
                          </span>
                        );
                      }
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                          style={{
                            backgroundColor: "rgba(232, 132, 78, 0.14)",
                            color: "#C45F27",
                          }}
                        >
                          <ArrowUpCircle className="h-3 w-3 shrink-0" />
                          <span>
                            {t("settings.about.statusAvailable", {
                              version: updateStatus.version,
                            })}
                          </span>
                        </span>
                      );
                    case "downloading": {
                      const hasTotal =
                        updateStatus.total !== null && updateStatus.total > 0;
                      const pct = hasTotal
                        ? Math.min(
                            100,
                            Math.max(
                              0,
                              Math.round(
                                (updateStatus.downloaded / updateStatus.total!) *
                                  100
                              )
                            )
                          )
                        : null;
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums"
                          style={{
                            backgroundColor: "rgba(232, 132, 78, 0.14)",
                            color: "#C45F27",
                          }}
                        >
                          <Download className="h-3 w-3 shrink-0" />
                          <span>
                            {pct !== null
                              ? t("settings.about.statusDownloading", {
                                  percent: pct,
                                })
                              : t("settings.about.statusDownloadingNoPct")}
                          </span>
                        </span>
                      );
                    }
                    case "readyToInstall":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                          style={{
                            backgroundColor: "rgba(47, 111, 78, 0.13)",
                            color: "#2F6F4E",
                          }}
                        >
                          <Check className="h-3 w-3 shrink-0" />
                          <span>
                            {t("settings.about.statusReady", {
                              version: updateStatus.version,
                            })}
                          </span>
                        </span>
                      );
                    case "installing":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                          style={{
                            backgroundColor: "rgba(232, 132, 78, 0.14)",
                            color: "#C45F27",
                          }}
                        >
                          <Loader2 className="h-3 w-3 animate-spin shrink-0" />
                          <span>
                            {t("settings.about.statusInstalling", {
                              version: updateStatus.version,
                            })}
                          </span>
                        </span>
                      );
                    case "error":
                      return (
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor: "rgba(220, 38, 38, 0.08)",
                            color: "#B91C1C",
                          }}
                        >
                          <span>{t("settings.about.statusError")}</span>
                        </span>
                      );
                  }
                };

                const renderPrimaryUpdateButton = () => {
                  if (isStoreManaged) {
                    return (
                      <button
                        type="button"
                        onClick={() => void updaterBridge.openStorePage()}
                        className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
                      >
                        <Store className="h-3.5 w-3.5 shrink-0" />
                        <span>{t("settings.about.openStore")}</span>
                      </button>
                    );
                  }
                  if (updateStatus?.status === "readyToInstall") {
                    return (
                      <button
                        type="button"
                        disabled={installingUpdate}
                        onClick={() => void handleInstallReadyUpdate()}
                        className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                      >
                        <RotateCw className="h-3.5 w-3.5 shrink-0" />
                        <span>
                          {installingUpdate
                            ? t("settings.about.installing")
                            : t("settings.about.restartAndInstall")}
                        </span>
                      </button>
                    );
                  }
                  if (updateStatus?.status === "downloading") {
                    return (
                      <button
                        type="button"
                        onClick={() => void handleOpenUpdaterWindow()}
                        className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
                      >
                        <Download className="h-3.5 w-3.5 shrink-0" />
                        <span>{t("settings.about.viewProgress")}</span>
                      </button>
                    );
                  }
                  if (
                    updateStatus?.status === "available" &&
                    !availableSkipped
                  ) {
                    return (
                      <button
                        type="button"
                        onClick={() => void handleOpenUpdaterWindow()}
                        className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                      >
                        <ArrowUpCircle className="h-3.5 w-3.5 shrink-0" />
                        <span>{t("settings.about.viewUpdate")}</span>
                      </button>
                    );
                  }
                  if (updateStatus?.status === "installing") {
                    return (
                      <button
                        type="button"
                        disabled
                        className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                      >
                        <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
                        <span>{t("settings.about.installing")}</span>
                      </button>
                    );
                  }
                  const isChecking =
                    checkingUpdates || updateStatus?.status === "checking";
                  return (
                    <button
                      type="button"
                      disabled={isChecking}
                      onClick={() => void handleCheckUpdates()}
                      className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                    >
                      {isChecking ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
                      ) : (
                        <ArrowUpCircle className="h-3.5 w-3.5 shrink-0" />
                      )}
                      <span>
                        {isChecking
                          ? t("settings.about.checking")
                          : t("settings.about.checkUpdates")}
                      </span>
                    </button>
                  );
                };

                const statusBadge = renderStatusBadge();

                return (
                <div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex items-center gap-3.5 p-4">
                      <AppIcon size="lg" />
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="text-[16px] font-semibold leading-tight">
                            DayNote
                          </h3>
                          {updateStatus?.currentVersion && (
                            <span
                              className="rounded-full px-1.5 py-0.5 font-mono text-[10.5px] font-medium leading-none"
                              style={{
                                backgroundColor: "rgba(80, 62, 20, 0.07)",
                                color: THEME.muted,
                              }}
                            >
                              v{updateStatus.currentVersion}
                            </span>
                          )}
                        </div>
                        <p
                          className="mt-1 text-[12px]"
                          style={{ color: THEME.muted }}
                        >
                          {t("settings.about.tagline")}
                        </p>
                        {statusBadge && (
                          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                            {statusBadge}
                          </div>
                        )}
                      </div>
                      {renderPrimaryUpdateButton()}
                    </div>

                    {aboutError && (
                      <div
                        className="border-t px-4 py-2 text-[11px] font-medium text-[#B91C1C]"
                        style={{
                          borderColor: THEME.border,
                          backgroundColor: "rgba(220, 38, 38, 0.06)",
                        }}
                      >
                        {aboutError}
                      </div>
                    )}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>
                    {t("settings.about.autoUpdateGroup")}
                  </div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    {isStoreManaged ? (
                      <div className="flex items-start gap-2.5 p-3.5">
                        <Store
                          className="mt-0.5 h-4 w-4 shrink-0"
                          style={{ color: THEME.accent }}
                        />
                        <p
                          className="text-[11.5px] leading-relaxed"
                          style={{ color: THEME.muted }}
                        >
                          {t("settings.about.msixAutoDesc")}
                        </p>
                      </div>
                    ) : (
                      <>
                        <div className="flex items-center justify-between gap-3.5 px-3.5 py-3">
                          <div className="min-w-0 flex-1">
                            <div className="text-[13px] font-semibold">
                              {t("settings.about.autoCheckTitle")}
                            </div>
                            <p
                              className="mt-0.5 text-[11.5px] leading-relaxed"
                              style={{ color: THEME.muted }}
                            >
                              {t("settings.about.autoCheckDesc")}
                            </p>
                          </div>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={settings.autoCheckUpdates}
                            aria-label={t("settings.about.autoCheckTitle")}
                            disabled={updatePrefsBusy}
                            onClick={() => void handleToggleAutoCheckUpdates()}
                            className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
                            style={{
                              backgroundColor: settings.autoCheckUpdates
                                ? THEME.accent
                                : "rgba(80, 62, 20, 0.16)",
                            }}
                          >
                            <span
                              className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                              style={{
                                transform: settings.autoCheckUpdates
                                  ? "translateX(16px)"
                                  : "translateX(2px)",
                              }}
                            />
                          </button>
                        </div>

                        <div
                          className={`flex items-center justify-between gap-3.5 border-t px-3.5 py-3 transition-opacity ${
                            settings.autoCheckUpdates ? "" : "opacity-55"
                          }`}
                          style={{ borderColor: THEME.border }}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="text-[13px] font-semibold">
                              {t("settings.about.autoDownloadTitle")}
                            </div>
                            <p
                              className="mt-0.5 text-[11.5px] leading-relaxed"
                              style={{ color: THEME.muted }}
                            >
                              {t("settings.about.autoDownloadDesc")}
                            </p>
                          </div>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={settings.autoDownloadUpdates}
                            aria-label={t("settings.about.autoDownloadTitle")}
                            disabled={
                              updatePrefsBusy || !settings.autoCheckUpdates
                            }
                            onClick={() =>
                              void handleToggleAutoDownloadUpdates()
                            }
                            className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
                            style={{
                              backgroundColor:
                                settings.autoCheckUpdates &&
                                settings.autoDownloadUpdates
                                  ? THEME.accent
                                  : "rgba(80, 62, 20, 0.16)",
                            }}
                          >
                            <span
                              className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                              style={{
                                transform: settings.autoDownloadUpdates
                                  ? "translateX(16px)"
                                  : "translateX(2px)",
                              }}
                            />
                          </button>
                        </div>

                        {settings.skippedUpdateVersion && (
                          <div
                            className="flex items-center justify-between gap-3 border-t px-3.5 py-2 text-[11.5px]"
                            style={{
                              borderColor: THEME.border,
                              color: THEME.muted,
                            }}
                          >
                            <span>
                              {t("settings.about.skippedHint", {
                                version: settings.skippedUpdateVersion,
                              })}
                            </span>
                            <button
                              type="button"
                              disabled={updatePrefsBusy}
                              onClick={() => void handleClearSkippedVersion()}
                              className="shrink-0 font-medium transition hover:underline disabled:opacity-50"
                              style={{ color: THEME.accent }}
                            >
                              {t("settings.about.clearSkipped")}
                            </button>
                          </div>
                        )}

                        {updatePrefsError && (
                          <div
                            className="border-t px-3.5 py-2 text-[11px] font-medium text-[#B91C1C]"
                            style={{
                              borderColor: THEME.border,
                              backgroundColor: "rgba(220, 38, 38, 0.06)",
                            }}
                          >
                            {updatePrefsError}
                          </div>
                        )}
                      </>
                    )}
                  </section>

                  <div className={GROUP_TITLE_CLASS}>{t("settings.about.linksGroup")}</div>
                  <section
                    className={SECTION_CARD_CLASS}
                    style={SECTION_CARD_STYLE}
                  >
                    <div className="flex items-center justify-between gap-3 px-3.5 py-2.5 text-[12.5px]">
                      <span className="font-medium">GitHub</span>
                      <button
                        type="button"
                        onClick={() => handleOpenExternal(GITHUB_URL)}
                        className="inline-flex items-center gap-1 text-[12px] font-medium transition hover:underline"
                        style={{ color: THEME.accent }}
                      >
                        <span>daybreakerx/DayNote</span>
                        <ExternalLink className="h-3 w-3 shrink-0" />
                      </button>
                    </div>

                    <div
                      className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
                      style={{ borderColor: THEME.border }}
                    >
                      <span className="font-medium">Microsoft Store</span>
                      <button
                        type="button"
                        onClick={() => handleOpenExternal(STORE_URL)}
                        className="inline-flex items-center gap-1 text-[12px] font-medium transition hover:underline"
                        style={{ color: THEME.accent }}
                      >
                        <span>{t("settings.about.storeAppName")}</span>
                        <ExternalLink className="h-3 w-3 shrink-0" />
                      </button>
                    </div>

                    <div
                      className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
                      style={{ borderColor: THEME.border }}
                    >
                      <span className="shrink-0 font-medium">WinGet</span>
                      <div className="flex min-w-0 items-center gap-1.5">
                        <span
                          className="truncate font-mono text-[11.5px] font-medium select-text"
                          style={{ color: THEME.muted }}
                        >
                          {WINGET_CMD}
                        </span>
                        <Tooltip
                          content={
                            copiedPkgKey === "winget"
                              ? t("common.copied")
                              : t("common.copy")
                          }
                          align="end"
                        >
                          <button
                            type="button"
                            aria-label={t("common.copy")}
                            onClick={() =>
                              handleCopyPkgCmd("winget", WINGET_CMD)
                            }
                            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                            style={{
                              color:
                                copiedPkgKey === "winget"
                                  ? "#047857"
                                  : THEME.muted,
                            }}
                          >
                            {copiedPkgKey === "winget" ? (
                              <Check className="h-3.5 w-3.5" />
                            ) : (
                              <Copy className="h-3.5 w-3.5" />
                            )}
                          </button>
                        </Tooltip>
                      </div>
                    </div>

                    <div
                      className="flex items-center justify-between gap-3 border-t px-3.5 py-2.5 text-[12.5px]"
                      style={{ borderColor: THEME.border }}
                    >
                      <span className="shrink-0 font-medium">Scoop</span>
                      <div className="flex min-w-0 items-center gap-1.5">
                        <Tooltip content={SCOOP_FULL_CMD} align="end" shrinkable>
                          <span
                            className="truncate font-mono text-[11.5px] font-medium select-text"
                            style={{ color: THEME.muted }}
                          >
                            {SCOOP_PREVIEW_CMD}
                          </span>
                        </Tooltip>
                        <Tooltip
                          content={
                            copiedPkgKey === "scoop"
                              ? t("common.copied")
                              : t("common.copy")
                          }
                          align="end"
                        >
                          <button
                            type="button"
                            aria-label={t("common.copy")}
                            onClick={() =>
                              handleCopyPkgCmd("scoop", SCOOP_FULL_CMD)
                            }
                            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/8"
                            style={{
                              color:
                                copiedPkgKey === "scoop"
                                  ? "#047857"
                                  : THEME.muted,
                            }}
                          >
                            {copiedPkgKey === "scoop" ? (
                              <Check className="h-3.5 w-3.5" />
                            ) : (
                              <Copy className="h-3.5 w-3.5" />
                            )}
                          </button>
                        </Tooltip>
                      </div>
                    </div>
                  </section>
                </div>
                );
              })()}
            </>
          )}
        </main>
      </div>
      </div>
    </Win10FrameWrapper>
  );
}
