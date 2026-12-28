import {
  ArrowUpCircle,
  BookOpen,
  ChevronLeft,
  Cloud,
  CloudAlert,
  CloudOff,
  Eye,
  EyeOff,
  Plus,
  Power,
  RefreshCw,
  Search,
  Settings,
  X,
} from "lucide-react";
import {
  type MouseEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { isTauriRuntime, syncBridge, trayBridge } from "../lib/bridge";
import { useI18n, type TranslationKey } from "../lib/i18n";
import { isAuthExpiredDismissed } from "../lib/syncAlert";
import { useDelayedSyncing } from "../lib/syncHelpers";
import type { SyncSnapshot } from "../types/sync";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { NOTE_THEMES } from "../types/note";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type TrayNoteStatus,
  type TraySnapshot,
} from "../types/settings";
import { AppIcon } from "./AppIcon";
import { Tooltip } from "./Tooltip";
import {
  formatTrayNoteTime,
  TRAY_PREVIEW_CHANNEL,
  type TrayPreviewChannelMessage,
} from "./TrayPreviewWindow";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  borderStrong: "#DCCF9C",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
  accentBorder: "#D9733D",
  hover: "#F1E7B2",
} as const;

type TrayFilter = "all" | TrayNoteStatus;

const FILTER_CHIPS: Array<{ key: TrayFilter; labelKey: TranslationKey }> = [
  { key: "all", labelKey: "tray.filter.all" },
  { key: "desktop", labelKey: "tray.filter.desktop" },
  { key: "docked", labelKey: "tray.filter.docked" },
  { key: "hidden", labelKey: "tray.filter.hidden" },
];

const STATUS_META: Record<
  TrayNoteStatus,
  { labelKey: TranslationKey; className: string }
> = {
  desktop: {
    labelKey: "tray.filter.desktop",
    className: "bg-[#503E14]/[0.06] text-[#7A725A]",
  },
  docked: {
    labelKey: "tray.filter.docked",
    className: "bg-[#E8844E]/[0.13] text-[#B9602F]",
  },
  hidden: {
    labelKey: "tray.filter.hidden",
    className: "border border-dashed border-[#DCCF9C] bg-transparent text-[#7A725A]",
  },
};

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

export function TrayMenuWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [snapshot, setSnapshot] = useState<TraySnapshot | null>(null);
  const [syncSnapshot, setSyncSnapshot] = useState<SyncSnapshot | null>(null);
  const showSyncSpinner = useDelayedSyncing(syncSnapshot?.status === "syncing");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<TrayFilter>("all");
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const closePreviewTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const previewHoveredRef = useRef(false);
  const previewOpenRef = useRef(false);
  const channelRef = useRef<BroadcastChannel | null>(null);
  const queryRef = useRef(query);
  queryRef.current = query;

  const clearClosePreviewTimer = useCallback(() => {
    if (closePreviewTimerRef.current) {
      clearTimeout(closePreviewTimerRef.current);
      closePreviewTimerRef.current = null;
    }
  }, []);

  const closePreviewNow = useCallback(() => {
    clearClosePreviewTimer();
    previewHoveredRef.current = false;
    setHoveredId(null);
    if (previewOpenRef.current) {
      previewOpenRef.current = false;
      fireAndForget(trayBridge.hidePreview());
    }
  }, [clearClosePreviewTimer]);

  const forceHidePreview = useCallback(() => {
    clearClosePreviewTimer();
    previewHoveredRef.current = false;
    previewOpenRef.current = false;
    setHoveredId(null);
    fireAndForget(trayBridge.hidePreview());
  }, [clearClosePreviewTimer]);

  const scheduleClosePreview = useCallback(
    (delayMs: number) => {
      clearClosePreviewTimer();
      closePreviewTimerRef.current = setTimeout(() => {
        closePreviewTimerRef.current = null;
        if (previewHoveredRef.current) return;
        setHoveredId(null);
        if (previewOpenRef.current) {
          previewOpenRef.current = false;
          fireAndForget(trayBridge.hidePreview());
        }
      }, delayMs);
    },
    [clearClosePreviewTimer]
  );

  const refreshMockSnapshot = useCallback(() => {
    if (isTauriRuntime()) return;
    fireAndForget(
      Promise.resolve(trayBridge.getSnapshot()).then((next) => {
        if (next) setSnapshot(next);
      })
    );
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let refreshedByEvent = false;

    fireAndForget(
      Promise.resolve(
        trayBridge.subscribeRefresh((next) => {
          if (!active || !next) return;
          refreshedByEvent = true;
          setSnapshot(next);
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
      Promise.resolve(trayBridge.getSnapshot()).then((next) => {
        if (active && next && !refreshedByEvent) setSnapshot(next);
      })
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (typeof BroadcastChannel === "undefined") return;
    const channel = new BroadcastChannel(TRAY_PREVIEW_CHANNEL);
    channelRef.current = channel;
    channel.onmessage = (event: MessageEvent<TrayPreviewChannelMessage>) => {
      const msg = event.data;
      if (!msg) return;
      if (msg.type === "preview-enter") {
        previewHoveredRef.current = true;
        previewOpenRef.current = true;
        clearClosePreviewTimer();
      } else if (msg.type === "preview-leave") {
        previewHoveredRef.current = false;
      } else if (msg.type === "preview-closed") {
        previewHoveredRef.current = false;
        previewOpenRef.current = false;
        clearClosePreviewTimer();
        setHoveredId(null);
      } else if (msg.type === "mock-refresh") {
        refreshMockSnapshot();
      }
    };
    return () => {
      clearClosePreviewTimer();
      channel.close();
      channelRef.current = null;
    };
  }, [clearClosePreviewTimer, refreshMockSnapshot]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        if (queryRef.current.length > 0) {
          setQuery("");
          return;
        }
        forceHidePreview();
        fireAndForget(trayBridge.hideTrayMenu());
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [forceHidePreview]);

  useEffect(() => {
    const onVisibilityChange = () => {
      if (document.hidden) {
        forceHidePreview();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [forceHidePreview]);

  const shortcuts = snapshot?.shortcuts ?? DEFAULT_SHORTCUTS;
  const notes = useMemo(() => snapshot?.notes ?? [], [snapshot?.notes]);

  const counts = useMemo(() => {
    let desktop = 0;
    let docked = 0;
    let hidden = 0;
    for (const item of notes) {
      if (item.status === "desktop") desktop += 1;
      else if (item.status === "docked") docked += 1;
      else if (item.status === "hidden") hidden += 1;
    }
    return {
      all: notes.length,
      desktop,
      docked,
      hidden,
    };
  }, [notes]);

  const filteredNotes = useMemo(() => {
    const normalizedQuery = query.trim().toLowerCase();
    return notes.filter((item) => {
      if (filter !== "all" && item.status !== filter) return false;
      if (!normalizedQuery) return true;
      return (
        item.title.toLowerCase().includes(normalizedQuery) ||
        item.preview.toLowerCase().includes(normalizedQuery)
      );
    });
  }, [filter, notes, query]);

  useEffect(() => {
    if (hoveredId && !filteredNotes.some((item) => item.id === hoveredId)) {
      closePreviewNow();
    }
  }, [closePreviewNow, filteredNotes, hoveredId]);

  const visibleCount = snapshot?.visibleCount ?? counts.desktop + counts.docked;
  const hiddenCount = snapshot?.hiddenCount ?? counts.hidden;

  const handleRowMouseEnter = (
    itemId: string,
    event: MouseEvent<HTMLButtonElement>
  ) => {
    clearClosePreviewTimer();
    const rowTop = event.currentTarget.getBoundingClientRect().top;
    setHoveredId(itemId);
    previewOpenRef.current = true;
    channelRef.current?.postMessage({ type: "menu-row-enter", noteId: itemId });
    fireAndForget(trayBridge.showPreview(itemId, rowTop));
  };

  const handleListMouseLeave = (event: MouseEvent<HTMLDivElement>) => {
    const movingLeftTowardPreview = event.clientX <= (win10Frame ? 20 : 12);
    scheduleClosePreview(movingLeftTowardPreview ? 260 : 160);
  };

  const handleRowClick = (itemId: string) => {
    forceHidePreview();
    fireAndForget(trayBridge.focusNote(itemId));
    refreshMockSnapshot();
  };

  const handleCreateNew = () => {
    forceHidePreview();
    fireAndForget(trayBridge.createNewNote());
    refreshMockSnapshot();
  };

  const handleShowAll = () => {
    forceHidePreview();
    fireAndForget(trayBridge.showAllNotes());
    refreshMockSnapshot();
  };

  const handleHideAll = () => {
    forceHidePreview();
    fireAndForget(trayBridge.hideAllNotes());
    refreshMockSnapshot();
  };

  const handleOpenSettings = () => {
    forceHidePreview();
    fireAndForget(trayBridge.openSettings());
  };

  const handleOpenCheatSheet = () => {
    forceHidePreview();
    fireAndForget(trayBridge.openCheatSheet());
  };

  const handleCheckUpdates = () => {
    forceHidePreview();
    fireAndForget(trayBridge.checkUpdates());
  };

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    fireAndForget(
      syncBridge
        .subscribeSyncChanged((snap) => {
          if (active && snap) setSyncSnapshot(snap);
        })
        .then((fn) => {
          if (active) unlisten = fn;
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
      unlisten?.();
    };
  }, []);

  const handleOpenAccount = () => {
    forceHidePreview();
    fireAndForget(syncBridge.openSettingsSection("account"));
  };

  const handleQuit = () => {
    forceHidePreview();
    fireAndForget(trayBridge.quitApp());
  };

  const newNoteShortcut = formatShortcutLabel(shortcuts.newNote) || t("common.notSet");
  const showAllShortcut = formatShortcutLabel(shortcuts.showAll) || t("common.notSet");
  const hideAllShortcut = formatShortcutLabel(shortcuts.hideAll) || t("common.notSet");

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex flex-col overflow-hidden border p-2 select-none ${
          win10Frame
            ? `h-full w-full ${WIN10_FRAME_CARD_CLASSES}`
            : "h-screen max-h-full w-screen max-w-full"
        }`}
        style={{
          backgroundColor: THEME.background,
          color: THEME.text,
          borderColor: THEME.border,
        }}
      >
        {/* Header */}
        <header
          onMouseEnter={closePreviewNow}
          className="flex shrink-0 items-center gap-2.5 px-1 pt-1 pb-2.5"
        >
          <AppIcon className="h-7 w-7 shrink-0" />
        <div className="min-w-0 flex-1">
          <div className="text-[13.5px] font-semibold leading-tight">
            DayNote
          </div>
          <div
            className="mt-0.5 truncate text-[11px] leading-tight"
            style={{ color: THEME.muted }}
          >
            {t("tray.countSummary", { visible: visibleCount, hidden: hiddenCount })}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          {(() => {
            if (isAuthExpiredDismissed(syncSnapshot)) {
              return null;
            }
            const st = syncSnapshot?.status ?? "logged_out";
            const hasConflict = Boolean(
              syncSnapshot && syncSnapshot.conflicts.length > 0
            );
            let tooltipText = t("tray.sync.offline");
            let color = "#A79E80";
            let icon = <CloudOff className="h-[15px] w-[15px]" />;

            if (st === "authorizing") {
              tooltipText = t("tray.sync.loggingIn");
              color = THEME.accent;
              icon = <RefreshCw className="h-[14px] w-[14px] animate-spin" />;
            } else if (st === "auth_expired") {
              tooltipText = t("tray.sync.authExpired");
              color = "#EF4444";
              icon = <CloudAlert className="h-[15px] w-[15px]" />;
            } else if (st === "deletion_pending") {
              tooltipText = t("tray.sync.deletionPending");
              color = "#EF4444";
              icon = <CloudAlert className="h-[15px] w-[15px]" />;
            } else if (st === "syncing" && showSyncSpinner) {
              tooltipText = t("tray.sync.syncing");
              color = THEME.accent;
              icon = <RefreshCw className="h-[14px] w-[14px] animate-spin" />;
            } else if (hasConflict || st === "error") {
              tooltipText = hasConflict
                ? t("tray.sync.conflicts", { count: syncSnapshot!.conflicts.length })
                : t("tray.sync.error", { error: syncSnapshot?.lastError || t("tray.sync.errorFallback") });
              color = "#D9733D";
              icon = <CloudAlert className="h-[15px] w-[15px]" />;
            } else if (st === "expired_readonly") {
              tooltipText = t("tray.sync.expired");
              color = "#7A725A";
              icon = <CloudOff className="h-[15px] w-[15px]" />;
            } else if (syncSnapshot?.loggedIn) {
              tooltipText = syncSnapshot.syncEnabled
                ? t("tray.sync.ok")
                : t("tray.sync.paused");
              color = syncSnapshot.syncEnabled ? "#5F584A" : "#A79E80";
              icon = <Cloud className="h-[15px] w-[15px]" />;
            }

            return (
              <Tooltip content={tooltipText} align="end">
                <button
                  type="button"
                  onClick={handleOpenAccount}
                  aria-label={t("tray.syncAria")}
                  className="grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[7px] transition-colors hover:bg-[#F1E7B2]"
                  style={{ color }}
                >
                  {icon}
                </button>
              </Tooltip>
            );
          })()}
          <Tooltip content={t("settings.title")} align="end">
            <button
              type="button"
              onClick={handleOpenSettings}
              aria-label={t("settings.title")}
              className="grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[7px] text-[#7A725A] transition-colors hover:bg-[#F1E7B2] hover:text-[#23201A]"
            >
              <Settings className="h-4 w-4" />
            </button>
          </Tooltip>
        </div>
      </header>

      {/* 3 Big Action Tiles */}
      <div
        onMouseEnter={closePreviewNow}
        className="grid shrink-0 grid-cols-3 gap-1.5"
      >
        <button
          type="button"
          onClick={handleCreateNew}
          className="flex h-[60px] flex-col items-center justify-center gap-1 rounded-[11px] border text-xs font-medium text-white transition active:scale-[0.98] hover:brightness-95"
          style={{
            background: "linear-gradient(180deg, #EE9260, #E57E46)",
            borderColor: THEME.accentBorder,
            boxShadow:
              "inset 0 1px 0 rgba(255, 255, 255, 0.25), 0 2px 6px -2px rgba(200, 90, 30, 0.5)",
          }}
        >
          <Plus className="h-[18px] w-[18px] stroke-[2]" />
          <span className="leading-none">{t("tray.newNote")}</span>
          <span className="font-mono text-[9.5px] font-medium leading-none text-white/80">
            {newNoteShortcut}
          </span>
        </button>

        <button
          type="button"
          onClick={handleShowAll}
          className="flex h-[60px] flex-col items-center justify-center gap-1 rounded-[11px] border bg-white/45 text-xs font-medium transition hover:bg-white/75 active:scale-[0.98]"
          style={{
            borderColor: THEME.border,
            boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.6)",
          }}
        >
          <Eye className="h-[18px] w-[18px] stroke-[1.8]" />
          <span className="leading-none">{t("tray.showAll")}</span>
          <span
            className="font-mono text-[9.5px] font-medium leading-none"
            style={{ color: THEME.muted }}
          >
            {showAllShortcut}
          </span>
        </button>

        <button
          type="button"
          onClick={handleHideAll}
          className="flex h-[60px] flex-col items-center justify-center gap-1 rounded-[11px] border bg-white/45 text-xs font-medium transition hover:bg-white/75 active:scale-[0.98]"
          style={{
            borderColor: THEME.border,
            boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.6)",
          }}
        >
          <EyeOff className="h-[18px] w-[18px] stroke-[1.8]" />
          <span className="leading-none">{t("tray.hideAll")}</span>
          <span
            className="font-mono text-[9.5px] font-medium leading-none"
            style={{ color: THEME.muted }}
          >
            {hideAllShortcut}
          </span>
        </button>
      </div>

      {/* Search input */}
      <label
        onMouseEnter={closePreviewNow}
        className="mt-2.5 mb-[7px] flex h-[31px] shrink-0 items-center gap-[7px] rounded-[9px] border border-[#E7DDB0] bg-white/60 px-2.5 text-[#7A725A] transition focus-within:border-[#E8844E] focus-within:bg-white focus-within:shadow-[0_0_0_3px_rgba(232,132,78,0.15)]"
      >
        <Search className="h-3.5 w-3.5 shrink-0" />
        <input
          ref={searchInputRef}
          type="text"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={t("tray.searchPlaceholder")}
          className="min-w-0 flex-1 border-0 bg-transparent text-xs text-[#23201A] outline-none placeholder:text-[#A79E80]"
        />
        {query.length > 0 ? (
          <button
            type="button"
            onClick={() => {
              setQuery("");
              searchInputRef.current?.focus();
            }}
            aria-label={t("common.clearSearch")}
            className="grid h-4 w-4 shrink-0 place-items-center rounded text-[#7A725A] transition-colors hover:bg-[#F1E7B2] hover:text-[#23201A]"
          >
            <X className="h-3 w-3" />
          </button>
        ) : (
          <kbd
            className="inline-flex h-[18px] shrink-0 items-center rounded border border-b-2 px-[5px] font-mono text-[10px] font-medium leading-none"
            style={{
              backgroundColor: "#FFFDF0",
              borderColor: THEME.borderStrong,
              color: "#4B4535",
            }}
          >
            Ctrl+F
          </kbd>
        )}
      </label>

      {/* Filter chips */}
      <div
        onMouseEnter={closePreviewNow}
        className="mb-[5px] flex shrink-0 items-center gap-[3px] px-px"
      >
        {FILTER_CHIPS.map((chip) => {
          const isActive = filter === chip.key;
          return (
            <button
              key={chip.key}
              type="button"
              onClick={() => setFilter(chip.key)}
              className={`flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded-full border px-2 text-[11px] transition-colors ${
                isActive
                  ? "border-[#DCCF9C] bg-[#FFFBEA] font-semibold text-[#23201A]"
                  : "border-transparent text-[#7A725A] hover:text-[#23201A]"
              }`}
            >
              <span>{t(chip.labelKey)}</span>
              <em className="font-mono text-[10px] not-italic opacity-60">
                {counts[chip.key]}
              </em>
            </button>
          );
        })}
      </div>

      {/* Flat note list */}
      <div
        onMouseLeave={handleListMouseLeave}
        className={`min-h-0 flex-1 -mx-0.5 px-0.5 ${SCROLLABLE_CLASS}`}
      >
        {filteredNotes.length === 0 ? (
          <div
            className="py-[22px] text-center text-[11.5px]"
            style={{ color: THEME.faint }}
          >
            {notes.length === 0 ? t("tray.noNotes") : t("tray.noMatchedNotes")}
          </div>
        ) : (
          filteredNotes.map((item) => {
            const isHovered = hoveredId === item.id;
            const statusMeta = STATUS_META[item.status] ?? STATUS_META.desktop;
            const timeLabel = formatTrayNoteTime(item.updatedAt);
            const swatch =
              NOTE_THEMES[item.color]?.swatch ?? NOTE_THEMES.yellow.swatch;

            return (
              <button
                key={item.id}
                type="button"
                onMouseEnter={(event) => handleRowMouseEnter(item.id, event)}
                onClick={() => handleRowClick(item.id)}
                className={`group flex h-[34px] w-full shrink-0 cursor-default items-center gap-[9px] rounded-lg px-2 text-left transition-colors ${
                  isHovered ? "bg-[#F1E7B2]" : "hover:bg-[#F1E7B2]"
                }`}
              >
                <span
                  className="h-2 w-2 shrink-0 rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.1)]"
                  style={{ backgroundColor: swatch }}
                />
                <span className="min-w-0 flex-1 truncate text-[12.5px]">
                  {item.title || t("common.untitled")}
                </span>
                <span
                  className="flex shrink-0 items-center gap-1.5 text-[10.5px]"
                  style={{ color: THEME.faint }}
                >
                  <span
                    className={`inline-flex items-center rounded-full px-1.5 py-[1px] text-[10px] leading-tight ${statusMeta.className}`}
                  >
                    {t(statusMeta.labelKey)}
                  </span>
                  {timeLabel && <span className="tabular-nums">{timeLabel}</span>}
                  <ChevronLeft
                    className={`h-3 w-3 shrink-0 stroke-[2.2] text-[#7A725A] transition-opacity ${
                      isHovered
                        ? "opacity-70"
                        : "opacity-0 group-hover:opacity-70"
                    }`}
                  />
                </span>
              </button>
            );
          })
        )}
      </div>

      {/* Footer bar */}
      <footer
        onMouseEnter={closePreviewNow}
        className="mt-1.5 flex shrink-0 items-center gap-0.5 border-t pt-1.5"
        style={{ borderColor: THEME.border }}
      >
        <button
          type="button"
          onClick={handleOpenCheatSheet}
          className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg text-[11.5px] text-[#5F584A] transition-colors hover:bg-[#F1E7B2] hover:text-[#23201A]"
        >
          <BookOpen className="h-3.5 w-3.5 shrink-0" />
          <span>{t("tray.cheatSheet")}</span>
        </button>

        <button
          type="button"
          onClick={handleCheckUpdates}
          className="relative flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg text-[11.5px] text-[#5F584A] transition-colors hover:bg-[#F1E7B2] hover:text-[#23201A]"
        >
          <span className="relative inline-flex items-center">
            <ArrowUpCircle className="h-3.5 w-3.5 shrink-0" />
            {snapshot?.hasUpdate && (
              <span
                className="absolute -top-0.5 -right-1 h-1.5 w-1.5 rounded-full ring-2 ring-[#FCF6CE]"
                style={{ backgroundColor: THEME.accent }}
              />
            )}
          </span>
          <span>
            {snapshot?.updateReady
              ? t("tray.updateReady")
              : t("tray.checkUpdates")}
          </span>
        </button>

        <button
          type="button"
          onClick={handleQuit}
          className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg text-[11.5px] text-[#5F584A] transition-colors hover:bg-red-500/10 hover:text-red-600"
        >
          <Power className="h-3.5 w-3.5 shrink-0" />
          <span>{t("tray.quit")}</span>
        </button>
      </footer>
      </div>
    </Win10FrameWrapper>
  );
}
