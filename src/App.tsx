import { useEffect, useRef, useState } from "react";
import { CheatSheetWindow } from "./components/CheatSheetWindow";
import { DocumentWindow } from "./components/DocumentWindow";
import { NotePopupWindow } from "./components/NotePopupWindow";
import { RecoveryWindow } from "./components/RecoveryWindow";
import { SettingsWindow } from "./components/SettingsWindow";
import { StickyNoteWindow } from "./components/StickyNoteWindow";
import { TrayMenuWindow } from "./components/TrayMenuWindow";
import { TrayPreviewWindow } from "./components/TrayPreviewWindow";
import { UpdaterWindow } from "./components/UpdaterWindow";
import {
  isTauriRuntime,
  noteBridge,
  notePopupBridge,
  type WindowBootstrapPayload,
} from "./lib/bridge";
import {
  parseMockNotePopupWidth,
  resolveMockNotePopupState,
} from "./lib/bridge/notePopupBridge";
import { useI18n } from "./lib/i18n";
import type { DockStatePayload, Note, TabSummary } from "./types/note";

interface ResolvedWindowState {
  windowLabel: string;
  groupId: string | null;
  note: Note;
  tabs: TabSummary[];
  pinned: boolean;
  collapsed: boolean;
}

function readQueryNoteId(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("noteId");
}

function readQueryWindowLabel(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("windowLabel");
}

function readQueryView(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("view");
}

function fallbackTabsForNote(note: Note): TabSummary[] {
  return [
    {
      id: note.meta.id,
      title: note.meta.title,
      color: note.meta.color,
    },
  ];
}

function NoteApp() {
  const initialQueryIdRef = useRef<string | null>(readQueryNoteId());
  const initialWindowLabelRef = useRef<string | null>(readQueryWindowLabel());
  const [bootstrap] = useState<WindowBootstrapPayload | null>(() =>
    noteBridge.consumeBootstrap(initialQueryIdRef.current)
  );
  const [windowState, setWindowState] = useState<ResolvedWindowState | null>(() => {
    if (!bootstrap) return null;
    const tabs =
      bootstrap.tabs && bootstrap.tabs.length > 0
        ? bootstrap.tabs
        : fallbackTabsForNote(bootstrap.note);
    return {
      windowLabel:
        bootstrap.windowLabel ||
        initialWindowLabelRef.current ||
        `note-${bootstrap.note.meta.id}`,
      groupId: bootstrap.groupId ?? null,
      note: bootstrap.note,
      tabs,
      pinned: bootstrap.pinned ?? bootstrap.note.meta.pinned,
      collapsed: bootstrap.collapsed ?? bootstrap.note.meta.collapsed,
    };
  });
  const [initialDockState] = useState<DockStatePayload | undefined>(
    () => bootstrap?.dockState
  );
  const { t } = useI18n();
  const [error, setError] = useState<string | null>(null);
  const revealedRef = useRef(false);

  // Fallback async load only when bootstrap snapshot was not consumed (e.g. F5 reload or browser preview).
  useEffect(() => {
    if (windowState) return;
    const queryWindowLabel = initialWindowLabelRef.current;
    const noteId = initialQueryIdRef.current;

    const toSingleState = (loaded: Note): ResolvedWindowState => ({
      windowLabel: queryWindowLabel || `note-${loaded.meta.id}`,
      groupId: null,
      note: loaded,
      tabs: fallbackTabsForNote(loaded),
      pinned: loaded.meta.pinned,
      collapsed: loaded.meta.collapsed,
    });

    const load = async () => {
      try {
        if (queryWindowLabel) {
          try {
            const state = await noteBridge.getWindowState(queryWindowLabel);
            if (state?.activeNote) {
              setWindowState({
                windowLabel: state.windowLabel || queryWindowLabel,
                groupId: state.groupId ?? null,
                note: state.activeNote,
                tabs:
                  state.tabs && state.tabs.length > 0
                    ? state.tabs
                    : fallbackTabsForNote(state.activeNote),
                pinned: state.pinned,
                collapsed: state.collapsed,
              });
              return;
            }
          } catch {
            // Fall through to note-level lookup when windowLabel is not registered yet.
          }
        }
        if (noteId) {
          const found = await noteBridge.getNote(noteId);
          setWindowState(toSingleState(found));
          return;
        }
        const all = await noteBridge.listNotes();
        if (all.length > 0) {
          setWindowState(toSingleState(all[0]));
        } else {
          const created = await noteBridge.createNote();
          setWindowState(toSingleState(created));
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    };

    void load();
  }, [windowState]);

  // Reveal the native window as soon as the first real frame paints (or after 60ms if
  // Chromium throttles rAF while WS_VISIBLE is false).
  useEffect(() => {
    if (revealedRef.current) return;
    if (!windowState && !error) return;
    const targetId =
      windowState?.windowLabel ??
      bootstrap?.windowLabel ??
      initialWindowLabelRef.current ??
      windowState?.note.meta.id ??
      initialQueryIdRef.current;
    if (!targetId) return;

    let done = false;
    let raf2 = 0;
    const reveal = () => {
      if (done) return;
      done = true;
      revealedRef.current = true;
      void noteBridge.revealCurrentWindow(targetId);
    };

    const raf1 = window.requestAnimationFrame(() => {
      raf2 = window.requestAnimationFrame(reveal);
    });
    const timer = window.setTimeout(reveal, 60);

    return () => {
      window.cancelAnimationFrame(raf1);
      if (raf2) window.cancelAnimationFrame(raf2);
      window.clearTimeout(timer);
    };
  }, [bootstrap?.windowLabel, error, windowState]);

  if (error) {
    return (
      <div className="flex h-screen items-center justify-center bg-amber-50 p-4 text-sm text-red-700">
        {t("app.loadNoteFailed", { error })}
      </div>
    );
  }

  if (!windowState) {
    return <div className="h-screen w-screen" />;
  }

  if (!isTauriRuntime()) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[460px] w-[360px] overflow-hidden rounded-xl shadow-xl">
          <StickyNoteWindow
            windowLabel={windowState.windowLabel}
            initialGroupId={windowState.groupId}
            initialNote={windowState.note}
            initialTabs={windowState.tabs}
            initialPinned={windowState.pinned}
            initialCollapsed={windowState.collapsed}
            initialDockState={initialDockState}
            autoFocusTitle={bootstrap?.autoFocusTitle}
            initialShortcuts={bootstrap?.shortcuts}
            initialDockHideMode={bootstrap?.dockHideMode}
            initialDockStripWidth={bootstrap?.dockStripWidth}
            initialDockPeekWidth={bootstrap?.dockPeekWidth}
            initialDockHandleLength={bootstrap?.dockHandleLength}
            initialNoteFontSize={bootstrap?.noteFontSize}
          />
        </div>
      </div>
    );
  }

  return (
    <StickyNoteWindow
      windowLabel={windowState.windowLabel}
      initialGroupId={windowState.groupId}
      initialNote={windowState.note}
      initialTabs={windowState.tabs}
      initialPinned={windowState.pinned}
      initialCollapsed={windowState.collapsed}
      initialDockState={initialDockState}
      autoFocusTitle={bootstrap?.autoFocusTitle}
      initialShortcuts={bootstrap?.shortcuts}
      initialDockHideMode={bootstrap?.dockHideMode}
      initialDockStripWidth={bootstrap?.dockStripWidth}
      initialDockPeekWidth={bootstrap?.dockPeekWidth}
      initialDockHandleLength={bootstrap?.dockHandleLength}
      initialNoteFontSize={bootstrap?.noteFontSize}
    />
  );
}

function NotePopupMockFrame() {
  const search = typeof window !== "undefined" ? window.location.search : "";
  const hasMockState = resolveMockNotePopupState(search) !== null;
  const requestedWidth = parseMockNotePopupWidth(search);
  const [measuredHeight, setMeasuredHeight] = useState<number | null>(null);
  const [viewportWidth, setViewportWidth] = useState<number>(() =>
    typeof window !== "undefined" ? window.innerWidth : 1280
  );

  useEffect(() => {
    if (!hasMockState && requestedWidth === null) return;
    const unsubResize = notePopupBridge.subscribeMockResize((height) => {
      setMeasuredHeight(height);
    });
    const handleResize = () => {
      setViewportWidth(window.innerWidth);
    };
    window.addEventListener("resize", handleResize);
    return () => {
      unsubResize();
      window.removeEventListener("resize", handleResize);
    };
  }, [hasMockState, requestedWidth]);

  if (!hasMockState && requestedWidth === null) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[260px] w-[240px] overflow-hidden rounded-xl shadow-xl">
          <NotePopupWindow />
        </div>
      </div>
    );
  }

  const targetWidth = requestedWidth ?? 240;
  const flushViewport = viewportWidth <= targetWidth + 16;

  if (flushViewport) {
    return (
      <div className="min-h-screen w-full overflow-hidden bg-transparent">
        <div
          className="w-full overflow-hidden rounded-xl shadow-xl"
          style={measuredHeight ? { height: `${measuredHeight}px` } : undefined}
        >
          <NotePopupWindow />
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
      <div
        className="overflow-hidden rounded-xl shadow-xl"
        style={{
          width: `${targetWidth}px`,
          height: measuredHeight ? `${measuredHeight}px` : undefined,
        }}
      >
        <NotePopupWindow />
      </div>
    </div>
  );
}

export function App() {
  const view = readQueryView();

  if (view === "updater") {
    if (isTauriRuntime()) {
      return <UpdaterWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[340px] w-[384px] overflow-hidden rounded-xl shadow-xl">
          <UpdaterWindow />
        </div>
      </div>
    );
  }

  if (view === "recovery") {
    if (isTauriRuntime()) {
      return <RecoveryWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[560px] w-[480px] overflow-hidden rounded-xl shadow-xl">
          <RecoveryWindow />
        </div>
      </div>
    );
  }

  if (view === "settings") {
    if (isTauriRuntime()) {
      return <SettingsWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[560px] w-[720px] overflow-hidden rounded-xl shadow-xl">
          <SettingsWindow />
        </div>
      </div>
    );
  }

  if (view === "tray") {
    if (isTauriRuntime()) {
      return <TrayMenuWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[490px] w-[308px] overflow-hidden rounded-xl shadow-xl">
          <TrayMenuWindow />
        </div>
      </div>
    );
  }

  if (view === "tray-preview") {
    if (isTauriRuntime()) {
      return <TrayPreviewWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[216px] w-[264px] overflow-hidden rounded-xl shadow-xl">
          <TrayPreviewWindow />
        </div>
      </div>
    );
  }

  if (view === "document") {
    if (isTauriRuntime()) {
      return <DocumentWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[720px] w-[880px] overflow-hidden rounded-xl shadow-xl">
          <DocumentWindow />
        </div>
      </div>
    );
  }

  if (view === "note-popup") {
    if (isTauriRuntime()) {
      return <NotePopupWindow />;
    }
    return <NotePopupMockFrame />;
  }

  if (view === "cheatsheet") {
    if (isTauriRuntime()) {
      return <CheatSheetWindow />;
    }
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[600px] w-[456px] overflow-hidden rounded-xl shadow-xl">
          <CheatSheetWindow />
        </div>
      </div>
    );
  }

  return <NoteApp />;
}

export default App;
