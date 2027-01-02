import { Plus, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  notePopupBridge,
  type MoreMenuPopupPayload,
  type NotePopupAction,
  type NotePopupStatePayload,
  type OverflowTabsPopupPayload,
  type SyncAlertPopupPayload,
} from "../lib/bridge/notePopupBridge";
import { useI18n } from "../lib/i18n";
import { formatShortcutLabel } from "../types/settings";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { NOTE_THEMES, type NoteColor } from "../types/note";
import { NoteMoreMenuContent } from "./note/NoteMoreMenuContent";
import { NoteSyncAlertCard } from "./note/NoteSyncAlertCard";
import { NoteWelcomeGuideCard } from "./note/NoteWelcomeGuideCard";

export function NotePopupWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [state, setState] = useState<NotePopupStatePayload | null>(null);
  const [stateVersion, setStateVersion] = useState(0);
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
        setStateVersion((v) => v + 1);
        setState(next);
      })
      .then((fn) => {
        if (active) unsub = fn;
        else fn();
      });

    return () => {
      active = false;
      unsub?.();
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
      return (
        <NoteMoreMenuContent
          color={payload.color}
          theme={theme}
          isMultiTab={payload.isMultiTab}
          collapsed={payload.collapsed}
          newNoteTabShortcut={payload.newNoteTabShortcut}
          cheatSheetShortcut={payload.cheatSheetShortcut}
          resetKey={`${stateVersion}:${payload.noteId}`}
          colorLabelTestId="note-popup-color-label"
          className="p-2"
          onSelectColor={(c) => sendAction({ type: "change-color", color: c })}
          onRename={() => sendAction({ type: "rename" })}
          onNewTab={() => sendAction({ type: "new-tab" })}
          onToggleCollapse={() => sendAction({ type: "toggle-collapse" })}
          onDetachTab={() =>
            sendAction({ type: "detach-tab", noteId: payload.noteId })
          }
          onMergeAll={() => sendAction({ type: "merge-all" })}
          onOpenCheatSheet={() => sendAction({ type: "open-cheatsheet" })}
          onOpenSettings={() => sendAction({ type: "open-settings" })}
          onConfirmDelete={() =>
            sendAction({ type: "delete-note", noteId: payload.noteId })
          }
        />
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
        <NoteWelcomeGuideCard
          theme={theme}
          className="p-2.5"
          onLogin={() => sendAction({ type: "welcome-guide-login" })}
          onDismiss={() => sendAction({ type: "welcome-guide-dismiss" })}
        />
      );
    }

    const payload = state.payload as SyncAlertPopupPayload;
    return (
      <NoteSyncAlertCard
        alert={payload.alert}
        theme={theme}
        descriptionClamp={2}
        className="p-2.5"
        onPrimaryAction={(action) =>
          sendAction({ type: "sync-alert-primary", action })
        }
        onDismiss={(alertKey) =>
          sendAction({ type: "sync-alert-dismiss", alertKey })
        }
      />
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
