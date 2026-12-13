import { useEffect, useState } from "react";
import { StickyNoteWindow } from "./components/StickyNoteWindow";
import { isTauriRuntime, noteBridge } from "./lib/bridge";
import type { Note } from "./types/note";

export function App() {
  const [note, setNote] = useState<Note | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const noteId = params.get("noteId");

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
  }, []);

  if (error) {
    return (
      <div className="flex h-screen items-center justify-center bg-amber-50 p-4 text-sm text-red-700">
        加载便签失败：{error}
      </div>
    );
  }

  if (!note) {
    return (
      <div className="flex h-screen items-center justify-center bg-[#FEF7C3] text-xs text-[#7A6D42]">
        正在打开便签…
      </div>
    );
  }

  if (!isTauriRuntime()) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-neutral-100 p-6">
        <div className="h-[460px] w-[360px] overflow-hidden rounded-xl shadow-xl">
          <StickyNoteWindow initialNote={note} />
        </div>
      </div>
    );
  }

  return <StickyNoteWindow initialNote={note} />;
}

export default App;
