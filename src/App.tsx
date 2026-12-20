import { useEffect, useRef, useState } from "react";
import { CheatSheetWindow } from "./components/CheatSheetWindow";
import { SettingsWindow } from "./components/SettingsWindow";
import { StickyNoteWindow } from "./components/StickyNoteWindow";
import { TrayMenuWindow } from "./components/TrayMenuWindow";
import { TrayPreviewWindow } from "./components/TrayPreviewWindow";
import { UpdaterWindow } from "./components/UpdaterWindow";
import {
  isTauriRuntime,
  noteBridge,
  type WindowBootstrapPayload,
} from "./lib/bridge";
import type { DockStatePayload, Note } from "./types/note";

function readQueryNoteId(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("noteId");
}

function readQueryView(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("view");
}

function NoteApp() {
  const initialQueryIdRef = useRef<string | null>(readQueryNoteId());
  const [bootstrap] = useState<WindowBootstrapPayload | null>(() =>
    noteBridge.consumeBootstrap(initialQueryIdRef.current)
  );
  const [note, setNote] = useState<Note | null>(() => bootstrap?.note ?? null);
  const [initialDockState] = useState<DockStatePayload | undefined>(
    () => bootstrap?.dockState
  );
  const [error, setError] = useState<string | null>(null);
  const revealedRef = useRef(false);

  // Fallback async load only when bootstrap snapshot was not consumed (e.g. F5 reload or browser preview).
  useEffect(() => {
    if (note) return;
    const noteId = initialQueryIdRef.current;

    const load = async () => {
      try {
        if (noteId) {
          const found = await noteBridge.getNote(noteId);
          setNote(found);
          return;
        }
        const all = await noteBridge.listNotes();
        if (all.length > 0) {
          setNote(all[0]);
        } else {
          const created = await noteBridge.createNote();
          setNote(created);
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    };

    void load();
  }, [note]);

  // Reveal the native window as soon as the first real frame paints (or after 60ms if
  // Chromium throttles rAF while WS_VISIBLE is false).
  useEffect(() => {
    if (revealedRef.current) return;
    if (!note && !error) return;
    const targetId = note?.meta.id ?? initialQueryIdRef.current;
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
  }, [error, note]);

  if (error) {
    return (
      <div className="flex h-screen items-center justify-center bg-amber-50 p-4 text-sm text-red-700">
        加载便签失败：{error}
      </div>
    );
  }

  if (!note) {
    return <div className="h-screen w-screen" />;
  }

  if (!isTauriRuntime()) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[460px] w-[360px] overflow-hidden rounded-xl shadow-xl">
          <StickyNoteWindow
            initialNote={note}
            initialDockState={initialDockState}
            autoFocusTitle={bootstrap?.autoFocusTitle}
            initialShortcuts={bootstrap?.shortcuts}
            initialDockPeekWidth={bootstrap?.dockPeekWidth}
            initialDockHandleLength={bootstrap?.dockHandleLength}
          />
        </div>
      </div>
    );
  }

  return (
    <StickyNoteWindow
      initialNote={note}
      initialDockState={initialDockState}
      autoFocusTitle={bootstrap?.autoFocusTitle}
      initialShortcuts={bootstrap?.shortcuts}
      initialDockPeekWidth={bootstrap?.dockPeekWidth}
      initialDockHandleLength={bootstrap?.dockHandleLength}
    />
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
        <div className="h-[320px] w-[360px] overflow-hidden rounded-xl shadow-xl">
          <UpdaterWindow />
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
        <div className="h-[560px] w-[520px] overflow-hidden rounded-xl shadow-xl">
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
