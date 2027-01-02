import {
  AlertCircle,
  BookOpen,
  ChevronDown,
  ExternalLink,
  Merge,
  Pencil,
  Plus,
  Settings,
  Sparkles,
  SquarePlus,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  notePopupBridge,
  type MoreMenuPopupPayload,
  type NotePopupAction,
  type NotePopupStatePayload,
  type OverflowTabsPopupPayload,
  type SyncAlertPopupPayload,
} from "../lib/bridge/notePopupBridge";
import { getNoteColorLabel, useI18n } from "../lib/i18n";
import { formatShortcutLabel } from "../types/settings";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { NOTE_COLORS, NOTE_THEMES, type NoteColor } from "../types/note";
import { Tooltip } from "./Tooltip";

export function NotePopupWindow() {
  const { t, locale } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [state, setState] = useState<NotePopupStatePayload | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [hoveredColor, setHoveredColor] = useState<NoteColor | null>(null);
  const confirmTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const contentRef = useRef<HTMLDivElement | null>(null);
  const lastRequestedHeightRef = useRef<number | null>(null);

  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    void notePopupBridge.getState().then((initial) => {
      if (active && initial) {
        setState(initial);
      }
    });

    void notePopupBridge
      .subscribeState((next) => {
        if (!active) return;
        setConfirmDelete(false);
        setHoveredColor(null);
        if (confirmTimerRef.current) {
          clearTimeout(confirmTimerRef.current);
          confirmTimerRef.current = null;
        }
        setState(next);
      })
      .then((fn) => {
        if (active) unsub = fn;
        else fn();
      });

    return () => {
      active = false;
      unsub?.();
      if (confirmTimerRef.current) {
        clearTimeout(confirmTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        void notePopupBridge.hide();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useLayoutEffect(() => {
    lastRequestedHeightRef.current = null;
    if (!state) return;
    const el = contentRef.current;
    if (!el) return;

    const syncHeight = () => {
      const node = contentRef.current;
      if (!node) return;
      const measuredHeight =
        Math.ceil(Math.max(node.scrollHeight, node.getBoundingClientRect().height)) +
        2;
      if (
        lastRequestedHeightRef.current !== null &&
        Math.abs(measuredHeight - lastRequestedHeightRef.current) < 1
      ) {
        return;
      }
      lastRequestedHeightRef.current = measuredHeight;
      void notePopupBridge.resizeHeight(measuredHeight);
    };

    syncHeight();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(syncHeight);
    ro.observe(el);
    return () => ro.disconnect();
  }, [state]);

  if (!state) {
    return <div className="h-full w-full" />;
  }

  const color: NoteColor =
    (state.payload as { color?: NoteColor }).color ?? "yellow";
  const theme = NOTE_THEMES[color] ?? NOTE_THEMES.yellow;
  const hoverBg = theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8";
  const subtleHoverBg = theme.isDark
    ? "hover:bg-white/[0.09]"
    : "hover:bg-black/[0.055]";

  const sendAction = (action: NotePopupAction, hideAfter = true) => {
    void notePopupBridge.emitAction(state.ownerLabel, action);
    if (hideAfter) {
      void notePopupBridge.hide();
    }
  };

  const handlePopupEnter = () => {
    if (!state.focus) {
      void notePopupBridge.emitAction(state.ownerLabel, {
        type: "popup-hover-enter",
      });
    }
  };

  const handlePopupLeave = () => {
    if (!state.focus) {
      void notePopupBridge.emitAction(state.ownerLabel, {
        type: "popup-hover-leave",
      });
    }
  };

  const renderContent = () => {
    if (state.kind === "more-menu") {
      const payload = state.payload as MoreMenuPopupPayload;
      const handleDeleteClick = () => {
        if (!confirmDelete) {
          setConfirmDelete(true);
          if (confirmTimerRef.current) clearTimeout(confirmTimerRef.current);
          confirmTimerRef.current = setTimeout(() => {
            confirmTimerRef.current = null;
            setConfirmDelete(false);
          }, 3000);
          return;
        }
        setConfirmDelete(false);
        sendAction({ type: "delete-note", noteId: payload.noteId });
      };

      return (
        <div className="flex flex-col p-2">
          <div
            className="flex items-center justify-between gap-2 px-1 pb-1.5 text-[10px] font-medium"
            style={{ color: theme.muted }}
          >
            <span className="shrink-0">{t("note.themeColor")}</span>
            <span
              data-testid="note-popup-color-label"
              className="min-w-0 truncate text-right font-medium transition-colors"
              style={{ color: hoveredColor ? theme.text : theme.muted }}
            >
              {getNoteColorLabel(hoveredColor ?? payload.color, locale)}
            </span>
          </div>
          <div className="flex items-center justify-between gap-1 px-1 pb-2">
            {NOTE_COLORS.map((c) => (
              <button
                key={c}
                type="button"
                aria-label={getNoteColorLabel(c, locale)}
                aria-pressed={c === payload.color}
                onMouseEnter={() => setHoveredColor(c)}
                onMouseLeave={() =>
                  setHoveredColor((prev) => (prev === c ? null : prev))
                }
                onFocus={() => setHoveredColor(c)}
                onBlur={() =>
                  setHoveredColor((prev) => (prev === c ? null : prev))
                }
                onClick={() => sendAction({ type: "change-color", color: c })}
                className="h-5 w-5 rounded-full transition hover:scale-110"
                style={{
                  backgroundColor: NOTE_THEMES[c].swatch,
                  outline: c === payload.color ? `2px solid ${theme.text}` : "none",
                  outlineOffset: "1px",
                }}
              />
            ))}
          </div>
          <div className="my-1 h-px" style={{ backgroundColor: theme.border }} />
          <button
            type="button"
            onClick={() => sendAction({ type: "rename" })}
            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <span className="flex min-w-0 items-center gap-2">
              <Pencil className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{t("note.rename")}</span>
            </span>
            <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
              F2
            </kbd>
          </button>
          <button
            type="button"
            onClick={() => sendAction({ type: "new-tab" })}
            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <span className="flex min-w-0 items-center gap-2">
              <SquarePlus className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{t("note.newTab")}</span>
            </span>
            <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
              {payload.newNoteTabShortcut}
            </kbd>
          </button>
          {payload.isMultiTab && (
            <>
              <button
                type="button"
                onClick={() => sendAction({ type: "toggle-collapse" })}
                className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
                style={{ color: theme.text }}
              >
                <ChevronDown className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{t("note.expandNote")}</span>
              </button>
              <button
                type="button"
                onClick={() =>
                  sendAction({ type: "detach-tab", noteId: payload.noteId })
                }
                className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
                style={{ color: theme.text }}
              >
                <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">{t("note.detachToWindow")}</span>
              </button>
            </>
          )}
          <button
            type="button"
            onClick={() => sendAction({ type: "merge-all" })}
            className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <Merge className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">{t("note.mergeAllNotes")}</span>
          </button>
          <button
            type="button"
            onClick={() => sendAction({ type: "open-cheatsheet" })}
            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <span className="flex min-w-0 items-center gap-2">
              <BookOpen className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{t("note.openCheatSheet")}</span>
            </span>
            <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
              {payload.cheatSheetShortcut}
            </kbd>
          </button>
          <button
            type="button"
            onClick={() => sendAction({ type: "open-settings" })}
            className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <Settings className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">{t("note.openSettings")}</span>
          </button>
          <div className="my-1 h-px" style={{ backgroundColor: theme.border }} />
          <button
            type="button"
            onClick={handleDeleteClick}
            className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
              confirmDelete
                ? "bg-red-500/15 text-red-500 hover:bg-red-500/20"
                : hoverBg
            }`}
            style={{ color: confirmDelete ? "#EF4444" : theme.text }}
          >
            <Trash2 className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">
              {confirmDelete ? t("note.confirmDeleteAgain") : t("note.deleteNote")}
            </span>
          </button>
        </div>
      );
    }

    if (state.kind === "overflow-tabs") {
      const payload = state.payload as OverflowTabsPopupPayload;
      return (
        <div className="flex flex-col p-1.5">
          <div
            className="flex items-center justify-between px-2 pb-1.5 pt-1 text-[10.5px] font-semibold"
            style={{ color: theme.muted }}
          >
            <span>
              {t("note.overflowTabsTitle", { count: payload.tabs.length })}
            </span>
            <span className="font-normal opacity-75">{t("note.clickToSwitch")}</span>
          </div>
          <div
            className={`max-h-[210px] overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full ${
              theme.isDark
                ? "[&::-webkit-scrollbar-thumb]:bg-white/[0.22] hover:[&::-webkit-scrollbar-thumb]:bg-white/[0.32]"
                : "[&::-webkit-scrollbar-thumb]:bg-black/[0.16] hover:[&::-webkit-scrollbar-thumb]:bg-black/[0.26]"
            }`}
          >
            {payload.tabs.map(({ tab, slotNumber }) => {
              const tabTheme = NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow;
              const shortcutHint =
                slotNumber <= 9
                  ? formatShortcutLabel(`CmdOrCtrl+${slotNumber}`)
                  : "";
              return (
                <div
                  key={tab.id}
                  role="button"
                  tabIndex={0}
                  onClick={() => sendAction({ type: "switch-tab", noteId: tab.id })}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      sendAction({ type: "switch-tab", noteId: tab.id });
                    }
                  }}
                  className={`group/dd flex h-[30px] cursor-default items-center gap-2 rounded-[7px] pl-2 pr-1.5 text-xs transition-colors ${subtleHoverBg}`}
                >
                  <span
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{
                      backgroundColor: tabTheme.swatch,
                      boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                    }}
                  />
                  <span className="min-w-0 flex-1 truncate">{tab.title}</span>
                  {shortcutHint && (
                    <kbd
                      className="shrink-0 font-mono text-[10px]"
                      style={{ color: theme.muted }}
                    >
                      {shortcutHint}
                    </kbd>
                  )}
                  <button
                    type="button"
                    aria-label={t("note.hideTabAria", { title: tab.title })}
                    onClick={(e) => {
                      e.stopPropagation();
                      sendAction({ type: "close-tab", noteId: tab.id });
                    }}
                    className={`grid h-5 w-5 shrink-0 place-items-center rounded-[5px] opacity-0 transition group-hover/dd:opacity-70 hover:!opacity-100 ${hoverBg}`}
                    style={{ color: theme.muted }}
                  >
                    <X className="h-[11px] w-[11px] stroke-[2.2]" />
                  </button>
                </div>
              );
            })}
          </div>
          <div className="my-1.5 h-px" style={{ backgroundColor: theme.border }} />
          <button
            type="button"
            onClick={() => sendAction({ type: "new-tab" })}
            className={`flex h-[30px] w-full items-center justify-between gap-2 rounded-[7px] px-2 text-left text-xs font-medium transition ${hoverBg}`}
            style={{ color: theme.text }}
          >
            <span className="flex min-w-0 items-center gap-2">
              <Plus className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{t("note.newTab")}</span>
            </span>
            <kbd className="shrink-0 font-mono text-[10px]" style={{ color: theme.muted }}>
              {payload.newNoteTabShortcut}
            </kbd>
          </button>
        </div>
      );
    }

    if (state.kind === "welcome-guide") {
      return (
        <div className="flex flex-col justify-between p-2.5">
          <div className="flex items-start justify-between gap-2">
            <div className="flex min-w-0 items-start gap-1.5">
              <Sparkles className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#E8844E]" />
              <div className="min-w-0">
                <div className="text-[12px] font-semibold leading-tight">
                  {t("note.welcomeGuide.title")}
                </div>
                <p
                  className="mt-1 line-clamp-3 text-[11px] leading-snug"
                  style={{ color: theme.muted }}
                >
                  {t("note.welcomeGuide.desc")}
                </p>
              </div>
            </div>
            <Tooltip content={t("note.welcomeGuide.dismiss")} align="end">
              <button
                type="button"
                aria-label={t("note.welcomeGuide.dismiss")}
                onClick={() => sendAction({ type: "welcome-guide-dismiss" })}
                className={`grid h-5 w-5 shrink-0 place-items-center rounded-md transition ${hoverBg}`}
                style={{ color: theme.muted }}
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
          </div>
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 pt-0.5">
            <button
              type="button"
              onClick={() => sendAction({ type: "welcome-guide-login" })}
              className="inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
            >
              {t("note.welcomeGuide.action")}
            </button>
            <button
              type="button"
              onClick={() => sendAction({ type: "welcome-guide-dismiss" })}
              className={`inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md px-2 text-[11px] font-medium transition ${hoverBg}`}
              style={{ color: theme.muted }}
            >
              {t("note.welcomeGuide.dismiss")}
            </button>
          </div>
        </div>
      );
    }

    const payload = state.payload as SyncAlertPopupPayload;
    const { alert } = payload;
    return (
      <div className="flex flex-col justify-between p-2.5">
        <div className="flex items-start justify-between gap-2">
          <div className="flex min-w-0 items-start gap-1.5">
            <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#EF4444]" />
            <div className="min-w-0">
              <div className="text-[12px] font-semibold leading-tight">
                {alert.title}
              </div>
              <p
                className="mt-1 line-clamp-2 text-[11px] leading-snug"
                style={{ color: theme.muted }}
              >
                {alert.description}
              </p>
            </div>
          </div>
          <Tooltip content={t("note.syncAlert.dismiss")} align="end">
            <button
              type="button"
              aria-label={t("note.syncAlert.dismiss")}
              onClick={() =>
                sendAction({
                  type: "sync-alert-dismiss",
                  alertKey: alert.alertKey,
                })
              }
              className={`grid h-5 w-5 shrink-0 place-items-center rounded-md transition ${hoverBg}`}
              style={{ color: theme.muted }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </Tooltip>
        </div>
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2 pt-0.5">
          <button
            type="button"
            onClick={() =>
              sendAction({
                type: "sync-alert-primary",
                action: alert.primaryAction,
              })
            }
            className="inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
          >
            {alert.primaryActionLabel}
          </button>
          <button
            type="button"
            onClick={() =>
              sendAction({
                type: "sync-alert-dismiss",
                alertKey: alert.alertKey,
              })
            }
            className={`inline-flex h-6 items-center justify-center whitespace-nowrap rounded-md px-2 text-[11px] font-medium transition ${hoverBg}`}
            style={{ color: theme.muted }}
          >
            {t("note.syncAlert.dismiss")}
          </button>
        </div>
      </div>
    );
  };

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        onMouseEnter={handlePopupEnter}
        onMouseLeave={handlePopupLeave}
        className={`flex flex-col overflow-hidden border select-none ${
          win10Frame
            ? `h-full w-full ${WIN10_FRAME_CARD_CLASSES}`
            : "h-full w-full rounded-xl"
        }`}
        style={{
          backgroundColor: theme.bg,
          borderColor: theme.border,
          color: theme.text,
        }}
      >
        <div ref={contentRef} className="shrink-0">
          {renderContent()}
        </div>
      </div>
    </Win10FrameWrapper>
  );
}
