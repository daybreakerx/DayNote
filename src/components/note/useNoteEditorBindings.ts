import {
  type Dispatch,
  type MutableRefObject,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
} from "react";
import { cheatsheetBridge, noteBridge, settingsBridge, syncBridge } from "../../lib/bridge";
import { useEditorFontZoom } from "../../lib/fontZoom";
import { t as tGlobal } from "../../lib/i18n";
import {
  ImageTooLargeError,
  preparePastedImage,
  SvgImageUnsupportedError,
} from "../../lib/imagePaste";
import type { DockVisualState, Note } from "../../types/note";
import {
  DEFAULT_NOTE_FONT_SIZE,
  MAX_NOTE_FONT_SIZE,
  MIN_NOTE_FONT_SIZE,
} from "../../types/settings";
import type { MarkdownEditorHandle } from "../ui/MarkdownEditor";
import { fireAndForget, getErrorMessage } from "./noteUtils";

interface UseNoteEditorBindingsParams {
  effectiveWindowLabel: string;
  noteId: string;
  setNote: Dispatch<SetStateAction<Note>>;
  noteWidthRef: MutableRefObject<number>;
  collapsed: boolean;
  collapsedRef: MutableRefObject<boolean>;
  setCollapsed: Dispatch<SetStateAction<boolean>>;
  expandedHeightRef: MutableRefObject<number>;
  dockVisualState: DockVisualState;
  noteFontSize: number;
  setNoteFontSize: Dispatch<SetStateAction<number>>;
  urgentFlushAfterSaveRef: MutableRefObject<boolean>;
  editorRef: RefObject<MarkdownEditorHandle | null>;
  refreshNoteTitles: () => Promise<void>;
  showTitleError: (message: string) => void;
}

export function useNoteEditorBindings({
  effectiveWindowLabel,
  noteId,
  setNote,
  noteWidthRef,
  collapsed,
  collapsedRef,
  setCollapsed,
  expandedHeightRef,
  dockVisualState,
  noteFontSize,
  setNoteFontSize,
  urgentFlushAfterSaveRef,
  editorRef,
  refreshNoteTitles,
  showTitleError,
}: UseNoteEditorBindingsParams) {
  // Listen for Markdown insertions from the CheatSheet window.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let rafId: number | null = null;

    fireAndForget(
      Promise.resolve(
        cheatsheetBridge.subscribeInsertMarkdown((payload) => {
          if (!active) return;
          if (collapsedRef.current) {
            setCollapsed(false);
            fireAndForget(
              noteBridge.patchWindowMeta(effectiveWindowLabel, {
                collapsed: false,
              })
            );
            fireAndForget(
              noteBridge.setWindowHeight(noteWidthRef.current, expandedHeightRef.current)
            );
            if (rafId !== null) window.cancelAnimationFrame(rafId);
            rafId = window.requestAnimationFrame(() => {
              rafId = null;
              if (!active) return;
              editorRef.current?.insertMarkdown(payload);
            });
            return;
          }
          editorRef.current?.insertMarkdown(payload);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      unsub?.();
    };
  }, [
    collapsedRef,
    editorRef,
    effectiveWindowLabel,
    expandedHeightRef,
    noteWidthRef,
    setCollapsed,
  ]);

  const commitNoteFontSize = useCallback((size: number) => {
    fireAndForget(settingsBridge.updateNoteFontSize(size));
  }, []);

  const noteFontMeasureReadyRef = useRef(false);
  useLayoutEffect(() => {
    if (!noteFontMeasureReadyRef.current) {
      noteFontMeasureReadyRef.current = true;
      return;
    }
    editorRef.current?.requestMeasure({ preserveScroll: true });
  }, [editorRef, noteFontSize]);

  const { fontBadge: noteFontBadge, isSavePending: isNoteFontSavePending } = useEditorFontZoom({
    fontSize: noteFontSize,
    min: MIN_NOTE_FONT_SIZE,
    max: MAX_NOTE_FONT_SIZE,
    defaultSize: DEFAULT_NOTE_FONT_SIZE,
    disabled: collapsed || dockVisualState === "hidden",
    onChange: setNoteFontSize,
    onCommit: commitNoteFontSize,
  });

  const handleOpenLink = useCallback((url: string) => {
    void noteBridge.openExternalUrl(url);
  }, []);

  const handleOpenWikilink = useCallback(
    async (target: string) => {
      try {
        await noteBridge.openOrCreateWikilink(target, noteId);
        await refreshNoteTitles();
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [noteId, refreshNoteTitles, showTitleError]
  );

  const handlePasteImage = useCallback(
    async (mimeType: string, bytes: Uint8Array): Promise<string | null> => {
      try {
        const prepared = await preparePastedImage(mimeType, bytes);
        const result = await noteBridge.savePastedImage(prepared.mimeType, prepared.bytes);
        urgentFlushAfterSaveRef.current = true;
        if (prepared.exceedsCloudLimit) {
          const syncSnap = await syncBridge.getSnapshot().catch(() => null);
          if (syncSnap?.loggedIn && syncSnap.syncEnabled) {
            showTitleError(tGlobal("note.imageTooLargeLocalOnly"));
          }
        }
        return result.relPath;
      } catch (error) {
        if (error instanceof ImageTooLargeError) {
          showTitleError(tGlobal("note.imageTooLargeLocalLimit"));
          return null;
        }
        if (error instanceof SvgImageUnsupportedError) {
          showTitleError(tGlobal("note.svgImageUnsupported"));
          return null;
        }
        showTitleError(tGlobal("note.pasteImageFailed", { error: getErrorMessage(error) }));
        return null;
      }
    },
    [showTitleError, urgentFlushAfterSaveRef]
  );

  const handleResolveImageSrc = useCallback(async (src: string): Promise<string | null> => {
    try {
      return await noteBridge.readNoteImage(src);
    } catch {
      return null;
    }
  }, []);

  const handleFoldedHeadingsChange = useCallback(
    (foldedHeadings: string[]) => {
      setNote((prev) =>
        prev.meta.id === noteId
          ? {
              ...prev,
              meta: { ...prev.meta, foldedHeadings },
            }
          : prev
      );
      fireAndForget(noteBridge.patchNote(noteId, { foldedHeadings }));
    },
    [noteId, setNote]
  );

  return {
    noteFontBadge,
    isNoteFontSavePending,
    handleOpenLink,
    handleOpenWikilink,
    handlePasteImage,
    handleResolveImageSrc,
    handleFoldedHeadingsChange,
  };
}
