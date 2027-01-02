import { ArrowUpRight, Eye, EyeOff } from "lucide-react";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { isTauriRuntime, trayBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { NOTE_THEMES } from "../types/note";
import type { TrayNoteSummary } from "../types/settings";

export const TRAY_PREVIEW_CHANNEL = "daynote.tray.preview";

export type TrayPreviewChannelMessage =
  | { type: "preview-enter" }
  | { type: "preview-leave" }
  | { type: "preview-closed" }
  | { type: "menu-row-enter"; noteId: string }
  | { type: "mock-refresh" };

export function formatTrayNoteTime(iso: string): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const now = new Date();
  const isToday =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  if (isToday) {
    const hours = String(date.getHours()).padStart(2, "0");
    const minutes = String(date.getMinutes()).padStart(2, "0");
    return `${hours}:${minutes}`;
  }
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${month}/${day}`;
}

const HEADING_PREFIX_RE = /^#{1,6}\s+/;

interface ParsedPreviewLine {
  text: string;
  isHeading: boolean;
}

function stripInlineMarkdown(text: string): string {
  return text
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, "$2")
    .replace(/\[\[([^\]]+)\]\]/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\*\*(.+?)\*\*/g, "$1")
    .replace(/~~(.+?)~~/g, "$1")
    .replace(/==(.+?)==/g, "$1")
    .replace(/\*([^\s*](?:[^*]*?[^\s*])?)\*/g, "$1");
}

function parsePreviewLines(raw: string): ParsedPreviewLine[] {
  const trimmed = raw.replace(/\r\n?/g, "\n").trim();
  if (!trimmed) return [];

  const result: ParsedPreviewLine[] = [];
  for (const rawLine of trimmed.split("\n")) {
    let line = rawLine.trim();
    if (!line) continue;

    const isHeading = HEADING_PREFIX_RE.test(line);
    if (isHeading) {
      line = line.replace(HEADING_PREFIX_RE, "");
    } else if (/^>\s?/.test(line)) {
      line = line.replace(/^>\s?/, "│ ");
    } else if (/^[-*]\s+\[\s\]\s+/.test(line)) {
      line = line.replace(/^[-*]\s+\[\s\]\s+/, "☐ ");
    } else if (/^[-*]\s+\[[xX]\]\s+/.test(line)) {
      line = line.replace(/^[-*]\s+\[[xX]\]\s+/, "☑ ");
    }

    const cleaned = stripInlineMarkdown(line).trim();
    if (!cleaned) continue;
    result.push({ text: cleaned, isHeading });
  }
  return result;
}

export function formatPreviewLines(raw: string): string[] {
  return parsePreviewLines(raw).map((item) => item.text);
}

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

export function TrayPreviewWindow() {
  const { t } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);

  const [note, setNote] = useState<TrayNoteSummary | null>(null);
  const closeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const channelRef = useRef<BroadcastChannel | null>(null);

  const clearCloseTimer = useCallback(() => {
    if (closeTimerRef.current) {
      clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        trayBridge.subscribePreview((next) => {
          if (!active) return;
          setNote(next);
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

    if (isTauriRuntime()) {
      fireAndForget(
        Promise.resolve(trayBridge.getLatestPreview()).then((latest) => {
          if (active && latest) {
            setNote((prev) => prev ?? latest);
          }
        })
      );
    } else {
      fireAndForget(
        Promise.resolve(trayBridge.getSnapshot()).then((snapshot) => {
          if (active && snapshot?.notes?.length) {
            setNote((prev) => prev ?? snapshot.notes[0]);
          }
        })
      );
    }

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
      if (event.data?.type === "menu-row-enter") {
        clearCloseTimer();
      }
    };
    return () => {
      clearCloseTimer();
      channel.close();
      channelRef.current = null;
    };
  }, [clearCloseTimer]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      clearCloseTimer();
      fireAndForget(trayBridge.hideTrayMenu());
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [clearCloseTimer]);

  if (!note) {
    return (
      <Win10FrameWrapper win10Frame={win10Frame}>
        <div
          className={`border select-none ${
            win10Frame
              ? `h-full w-full ${WIN10_FRAME_CARD_CLASSES}`
              : "h-full w-full"
          }`}
          style={{
            backgroundColor: NOTE_THEMES.yellow.bg,
            borderColor: NOTE_THEMES.yellow.border,
          }}
        />
      </Win10FrameWrapper>
    );
  }

  const theme = NOTE_THEMES[note.color] ?? NOTE_THEMES.yellow;
  const isHidden = note.status === "hidden";
  const timeLabel = formatTrayNoteTime(note.updatedAt);
  const previewLines = parsePreviewLines(note.preview);
  const firstHeadingIndex = previewLines.findIndex((item) => item.isHeading);

  const handleMouseEnter = () => {
    clearCloseTimer();
    channelRef.current?.postMessage({ type: "preview-enter" });
  };

  const handleMouseLeave = () => {
    channelRef.current?.postMessage({ type: "preview-leave" });
    clearCloseTimer();
    closeTimerRef.current = setTimeout(() => {
      closeTimerRef.current = null;
      fireAndForget(trayBridge.hidePreview());
      channelRef.current?.postMessage({ type: "preview-closed" });
    }, 150);
  };

  const handleFocusNote = () => {
    clearCloseTimer();
    fireAndForget(trayBridge.focusNote(note.id));
    if (!isTauriRuntime()) {
      setNote((prev) => (prev ? { ...prev, status: "desktop" } : null));
      channelRef.current?.postMessage({ type: "mock-refresh" });
    }
  };

  const handleHideNote = () => {
    clearCloseTimer();
    fireAndForget(trayBridge.hideNote(note.id));
    fireAndForget(trayBridge.hidePreview());
    channelRef.current?.postMessage({ type: "preview-closed" });
    if (!isTauriRuntime()) {
      setNote((prev) => (prev ? { ...prev, status: "hidden" } : null));
      channelRef.current?.postMessage({ type: "mock-refresh" });
    }
  };

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
        className={`flex flex-col overflow-hidden border select-none ${
          win10Frame
            ? `h-full w-full ${WIN10_FRAME_CARD_CLASSES}`
            : "h-full w-full"
        }`}
        style={{
          backgroundColor: theme.bg,
          color: theme.text,
          borderColor: theme.border,
        }}
      >
      <header
        className="flex shrink-0 items-center gap-[7px] border-b px-[11px] py-[9px]"
        style={{
          backgroundColor: theme.headerBg,
          borderColor: theme.border,
        }}
      >
        <span
          className="h-2 w-2 shrink-0 rounded-full"
          style={{
            backgroundColor: theme.swatch,
            boxShadow: theme.isDark
              ? "inset 0 0 0 1px rgba(255, 255, 255, 0.16)"
              : "inset 0 0 0 1px rgba(0, 0, 0, 0.1)",
          }}
        />
        <span className="min-w-0 flex-1 truncate text-[12.5px] font-semibold leading-tight">
          {note.title || t("common.untitled")}
        </span>
        {timeLabel && (
          <span
            className="shrink-0 text-[10.5px] tabular-nums"
            style={{ color: theme.muted }}
          >
            {timeLabel}
          </span>
        )}
      </header>

      <div className="relative min-h-0 flex-1 overflow-hidden px-3 pt-[9px] pb-3">
        {previewLines.length > 0 ? (
          <p className="line-clamp-6 whitespace-pre-wrap break-words text-[12.5px] leading-[1.6]">
            {previewLines.map((line, index) => (
              <Fragment key={index}>
                {index > 0 && "\n"}
                {index === firstHeadingIndex ? (
                  <span className="font-semibold">{line.text}</span>
                ) : (
                  line.text
                )}
              </Fragment>
            ))}
          </p>
        ) : (
          <p
            className="text-[12px] italic leading-[1.6]"
            style={{ color: theme.muted }}
          >
            {t("preview.emptyNote")}
          </p>
        )}
        <div
          className="pointer-events-none absolute inset-x-0 bottom-0 h-[26px]"
          style={{
            background: `linear-gradient(transparent, ${theme.bg})`,
          }}
        />
      </div>

      <footer
        className="flex shrink-0 items-center gap-1.5 border-t px-[9px] py-[7px]"
        style={{
          borderColor: theme.border,
          backgroundColor: `color-mix(in srgb, ${theme.headerBg} 65%, ${theme.bg})`,
        }}
      >
        <button
          type="button"
          onClick={handleFocusNote}
          className="inline-flex h-[26px] flex-1 items-center justify-center gap-[5px] rounded-[7px] px-2 text-[11.5px] font-medium text-white transition hover:brightness-95 active:scale-[0.98]"
          style={{ backgroundColor: theme.accent }}
        >
          {isHidden ? (
            <Eye className="h-[13px] w-[13px] shrink-0" />
          ) : (
            <ArrowUpRight className="h-[13px] w-[13px] shrink-0" />
          )}
          <span>{isHidden ? t("preview.restoreToDesktop") : t("preview.bringToFront")}</span>
        </button>

        {!isHidden && (
          <button
            type="button"
            onClick={handleHideNote}
            className="inline-flex h-[26px] flex-1 items-center justify-center gap-[5px] rounded-[7px] border px-2 text-[11.5px] font-medium transition hover:brightness-95 active:scale-[0.98]"
            style={{
              borderColor: theme.border,
              color: theme.text,
              backgroundColor: theme.isDark
                ? "rgba(255, 255, 255, 0.06)"
                : `color-mix(in srgb, ${theme.bg} 75%, #ffffff)`,
            }}
          >
            <EyeOff className="h-[13px] w-[13px] shrink-0" />
            <span>{t("preview.hide")}</span>
          </button>
        )}
      </footer>
      </div>
    </Win10FrameWrapper>
  );
}
