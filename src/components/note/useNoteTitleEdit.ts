import {
  type Dispatch,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type MutableRefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { noteBridge } from "../../lib/bridge";
import type { Note, TabSummary } from "../../types/note";
import { fireAndForget, getErrorMessage } from "./noteUtils";

interface UseNoteTitleEditParams {
  noteId: string;
  noteTitle: string;
  autoFocusTitle: boolean;
  currentNoteIdRef: MutableRefObject<string>;
  lastTypingAtRef: MutableRefObject<number>;
  setNote: Dispatch<SetStateAction<Note>>;
  setTabs: Dispatch<SetStateAction<TabSummary[]>>;
  refreshNoteTitlesRef: MutableRefObject<() => Promise<void>>;
  cancelHoverIntentRef: MutableRefObject<() => void>;
}

export function useNoteTitleEdit({
  noteId,
  noteTitle,
  autoFocusTitle,
  currentNoteIdRef,
  lastTypingAtRef,
  setNote,
  setTabs,
  refreshNoteTitlesRef,
  cancelHoverIntentRef,
}: UseNoteTitleEditParams) {
  const [editingTitle, setEditingTitle] = useState(Boolean(autoFocusTitle));
  const [titleDraft, setTitleDraft] = useState(noteTitle);
  const [titleError, setTitleError] = useState<string | null>(null);

  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const titleEditingRef = useRef(Boolean(autoFocusTitle));
  const titleErrorTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const titleDragCleanupRef = useRef<(() => void) | null>(null);

  const showTitleError = useCallback((message: string) => {
    setTitleError(message);
    if (titleErrorTimerRef.current) {
      clearTimeout(titleErrorTimerRef.current);
    }
    titleErrorTimerRef.current = setTimeout(() => {
      titleErrorTimerRef.current = null;
      setTitleError(null);
    }, 2500);
  }, []);

  // Focus and select the title input whenever title editing starts (also handles autoFocusTitle on mount)
  useEffect(() => {
    if (!editingTitle) return;
    const input = titleInputRef.current;
    if (!input) return;

    input.focus();
    input.select();
    const raf = window.requestAnimationFrame(() => {
      input.focus();
      input.select();
    });
    const timer = setTimeout(() => {
      if (document.activeElement !== input) {
        input.focus();
        input.select();
      }
    }, 50);

    return () => {
      window.cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [editingTitle]);

  useEffect(() => {
    return () => {
      if (titleErrorTimerRef.current) {
        clearTimeout(titleErrorTimerRef.current);
        titleErrorTimerRef.current = null;
      }
      titleDragCleanupRef.current?.();
      titleDragCleanupRef.current = null;
    };
  }, []);

  const beginTitleEdit = useCallback(() => {
    cancelHoverIntentRef.current();
    titleEditingRef.current = true;
    setTitleDraft(noteTitle);
    setEditingTitle(true);
  }, [cancelHoverIntentRef, noteTitle]);

  const cancelTitleEdit = useCallback(() => {
    titleEditingRef.current = false;
    setTitleDraft(noteTitle);
    setEditingTitle(false);
  }, [noteTitle]);

  const commitTitleEdit = useCallback(async () => {
    if (!titleEditingRef.current) return;
    titleEditingRef.current = false;
    setEditingTitle(false);

    const originalTitle = noteTitle;
    if (titleDraft.trim() === originalTitle) {
      setTitleDraft(originalTitle);
      return;
    }

    try {
      const updated = await noteBridge.renameNote(noteId, titleDraft);
      if (currentNoteIdRef.current === updated.meta.id) {
        setTitleDraft(updated.meta.title);
        setTitleError(null);
      }
      setNote((prev) =>
        prev.meta.id === updated.meta.id
          ? {
              ...prev,
              meta: { ...prev.meta, title: updated.meta.title },
            }
          : prev
      );
      setTabs((prev) =>
        prev.map((t) => (t.id === updated.meta.id ? { ...t, title: updated.meta.title } : t))
      );
      await refreshNoteTitlesRef.current();
    } catch (error) {
      // Keep the user's draft title and remain in edit mode so they can fix it without retyping.
      if (currentNoteIdRef.current === noteId) {
        titleEditingRef.current = true;
        setEditingTitle(true);
      }
      showTitleError(getErrorMessage(error));
    }
  }, [
    currentNoteIdRef,
    noteId,
    noteTitle,
    refreshNoteTitlesRef,
    setNote,
    setTabs,
    showTitleError,
    titleDraft,
  ]);

  const handleTitleDraftChange = useCallback(
    (nextValue: string) => {
      lastTypingAtRef.current = Date.now();
      setTitleDraft(nextValue);
    },
    [lastTypingAtRef]
  );

  const handleTitleKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLInputElement>) => {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        event.stopPropagation();
        void commitTitleEdit();
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        cancelTitleEdit();
      }
    },
    [cancelTitleEdit, commitTitleEdit]
  );

  const handleTitleMouseDown = useCallback((event: ReactMouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    if (event.button !== 0 || event.detail > 1) return;

    titleDragCleanupRef.current?.();

    const startX = event.clientX;
    const startY = event.clientY;
    const cleanup = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("blur", onMouseUp);
      if (titleDragCleanupRef.current === cleanup) {
        titleDragCleanupRef.current = null;
      }
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      if ((moveEvent.buttons & 1) === 0) {
        cleanup();
        return;
      }
      const dist = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY);
      if (dist >= 4) {
        cleanup();
        fireAndForget(noteBridge.startWindowDragging());
      }
    };

    const onMouseUp = () => {
      cleanup();
    };

    titleDragCleanupRef.current = cleanup;
    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("blur", onMouseUp);
  }, []);

  return {
    editingTitle,
    setEditingTitle,
    titleEditingRef,
    titleDraft,
    setTitleDraft,
    titleError,
    titleInputRef,
    showTitleError,
    beginTitleEdit,
    cancelTitleEdit,
    commitTitleEdit,
    handleTitleDraftChange,
    handleTitleKeyDown,
    handleTitleMouseDown,
  };
}
