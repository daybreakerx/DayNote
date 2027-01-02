import {
  ObsidianMarkdownEditor,
  type EditorMode,
  type ObsidianMarkdownEditorHandle,
} from "@daybreakerx/markdown-editor/react";
import type { Extension } from "@codemirror/state";
import { EditorView, ViewPlugin } from "@codemirror/view";
import {
  AlertTriangle,
  BookOpen,
  Check,
  Copy,
  FileText,
  FolderOpen,
  ListTree,
  Minus,
  PanelLeftClose,
  PencilLine,
  RefreshCw,
  Save,
  Search,
  Square,
  X,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  documentBridge,
  isTauriRuntime,
  noteBridge,
  settingsBridge,
  syncBridge,
} from "../lib/bridge";
import { useEditorFontZoom } from "../lib/fontZoom";
import {
  MAX_LOCAL_IMAGE_BYTES,
  runWithImagePasteLimit,
} from "../lib/imagePaste";
import {
  buildDocumentOutline,
  findActiveOutlineIndex,
} from "../lib/documentOutline";
import {
  applyReadingDomHighlights,
  clearReadingDomHighlights,
  createSearchHighlightExtension,
  findAllMatches,
  findReadingDomRanges,
  setSearchHighlightsEffect,
  wrapMatchIndex,
} from "../lib/documentSearch";
import { getEditorLabels, useI18n } from "../lib/i18n";
import { adaptResolvedImageSrc, clearBlobUrlCache } from "../lib/resolveImageSrc";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import type { DocumentSnapshot } from "../types/document";
import {
  clampDocumentContentWidth,
  clampDocumentFontSize,
  DEFAULT_DOCUMENT_CONTENT_WIDTH,
  DEFAULT_DOCUMENT_FONT_SIZE,
  formatShortcutLabel,
  MAX_DOCUMENT_CONTENT_WIDTH,
  MAX_DOCUMENT_FONT_SIZE,
  MIN_DOCUMENT_CONTENT_WIDTH,
  MIN_DOCUMENT_FONT_SIZE,
} from "../types/settings";
import { DocumentFindBar } from "./DocumentFindBar";
import { Tooltip } from "./Tooltip";
import { ModalShell } from "./ModalShell";

const DOC_THEME = {
  bg: "#FDFCF8",
  headerBg: "#F5F2E9",
  border: "#E6E0D0",
  borderStrong: "#D6CEB8",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A59D86",
  accent: "#E8844E",
} as const;

const DOC_EDITOR_VARS = {
  "--dn-bg": DOC_THEME.bg,
  "--dn-text": DOC_THEME.text,
  "--dn-muted": DOC_THEME.muted,
  "--dn-accent": DOC_THEME.accent,
  "--dn-border": DOC_THEME.border,
  "--dn-code-bg": "rgba(35, 32, 26, 0.065)",
  "--dn-quote-border": "rgba(35, 32, 26, 0.22)",
  "--dn-highlight-bg": "rgba(250, 204, 21, 0.42)",
} as CSSProperties;

function readQueryDocWindowLabel(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("docWindowLabel");
}

function createViewCaptureExtension(sink: {
  current: EditorView | null;
}): Extension {
  return ViewPlugin.define((view) => {
    sink.current = view;
    return {
      destroy() {
        if (sink.current === view) sink.current = null;
      },
    };
  });
}

function resolveRelativeMarkdownPath(parentDir: string, href: string): string | null {
  const trimmed = href.trim();
  if (!trimmed || /^[a-z][a-z0-9+.-]*:/i.test(trimmed)) return null;
  const clean = trimmed.split(/[?#]/)[0];
  if (!/\.(md|markdown)$/i.test(clean)) return null;
  if (!parentDir) return clean;
  const sep = parentDir.includes("\\") ? "\\" : "/";
  const normalizedHref = clean.replace(/[\\/]+/g, sep).replace(/^\.[\\/]/, "");
  return `${parentDir.replace(/[\\/]+$/, "")}${sep}${normalizedHref}`;
}

export function DocumentWindow() {
  const win10Css = isWin10CssFrame();
  useWin10TransparentDocument(win10Css);
  const { locale, t } = useI18n();
  const editorLabels = useMemo(() => getEditorLabels(locale), [locale]);
  const initialLabelRef = useRef<string | null>(readQueryDocWindowLabel());
  const initialPrefsRef = useRef(documentBridge.consumePrefsBootstrap());

  const [snapshot, setSnapshot] = useState<DocumentSnapshot | null>(() =>
    documentBridge.consumeBootstrap(initialLabelRef.current)
  );
  const [content, setContent] = useState<string>(() => snapshot?.content ?? "");
  const [savedContent, setSavedContent] = useState<string>(
    () => snapshot?.content ?? ""
  );
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mode, setMode] = useState<EditorMode>("live");
  const [saving, setSaving] = useState(false);
  const [saveToast, setSaveToast] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [externalNotice, setExternalNotice] = useState<
    "modified" | "deleted" | null
  >(null);
  const [confirmCloseOpen, setConfirmCloseOpen] = useState(false);
  const unsavedDialogTitleId = useId();
  const unsavedDialogDescId = useId();
  const [maximized, setMaximized] = useState(false);

  // Adjustable centered content width & font size
  const [contentWidth, setContentWidth] = useState<number>(() =>
    initialPrefsRef.current?.contentWidth
      ? clampDocumentContentWidth(initialPrefsRef.current.contentWidth)
      : DEFAULT_DOCUMENT_CONTENT_WIDTH
  );
  const [documentFontSize, setDocumentFontSize] = useState<number>(() =>
    initialPrefsRef.current?.fontSize
      ? clampDocumentFontSize(initialPrefsRef.current.fontSize)
      : DEFAULT_DOCUMENT_FONT_SIZE
  );
  const [mainWidth, setMainWidth] = useState<number>(0);
  const [widthDragging, setWidthDragging] = useState<"left" | "right" | null>(null);
  const [widthBadge, setWidthBadge] = useState<string | null>(null);

  // Find & Replace state
  const [findOpen, setFindOpen] = useState(false);
  const [findFocusNonce, setFindFocusNonce] = useState(0);
  const [findQuery, setFindQuery] = useState("");
  const [replaceText, setReplaceText] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [replaceExpanded, setReplaceExpanded] = useState(false);
  const [activeMatchIdx, setActiveMatchIdx] = useState(-1);
  const [readingMatchCount, setReadingMatchCount] = useState(0);

  // Left outline / TOC sidebar (default collapsed)
  const [outlineOpen, setOutlineOpen] = useState(false);
  const [visibleTopLine, setVisibleTopLine] = useState(1);
  const outlineItemRefs = useRef<Map<number, HTMLButtonElement>>(new Map());

  const mainRef = useRef<HTMLElement | null>(null);
  const mainWidthRef = useRef(mainWidth);
  mainWidthRef.current = mainWidth;
  const contentWidthRef = useRef(contentWidth);
  contentWidthRef.current = contentWidth;
  const widthDraggingRef = useRef(widthDragging);
  widthDraggingRef.current = widthDragging;
  const widthSaveTimerRef = useRef<number | null>(null);
  const widthBadgeTimerRef = useRef<number | null>(null);
  const widthDragCleanupRef = useRef<(() => void) | null>(null);

  const editorRef = useRef<ObsidianMarkdownEditorHandle | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const editorHostRef = useRef<HTMLDivElement | null>(null);
  const readingRangesRef = useRef<Range[]>([]);
  const revealedRef = useRef(false);
  const toastTimerRef = useRef<number | null>(null);

  const commitDocumentFontSize = useCallback((size: number) => {
    void settingsBridge.updateDocumentFontSize(size).catch(() => {});
  }, []);

  const { fontBadge, isSavePending: isFontSavePending } = useEditorFontZoom({
    fontSize: documentFontSize,
    min: MIN_DOCUMENT_FONT_SIZE,
    max: MAX_DOCUMENT_FONT_SIZE,
    defaultSize: DEFAULT_DOCUMENT_FONT_SIZE,
    disabled: confirmCloseOpen,
    onChange: setDocumentFontSize,
    onCommit: commitDocumentFontSize,
  });

  const showWidthBadge = useCallback((width: number, autoHide = true) => {
    setWidthBadge(`${width}px`);
    if (widthBadgeTimerRef.current !== null) {
      window.clearTimeout(widthBadgeTimerRef.current);
      widthBadgeTimerRef.current = null;
    }
    if (autoHide) {
      widthBadgeTimerRef.current = window.setTimeout(() => {
        widthBadgeTimerRef.current = null;
        setWidthBadge(null);
      }, 950);
    }
  }, []);

  const persistContentWidth = useCallback((width: number) => {
    const clamped = clampDocumentContentWidth(width);
    if (widthSaveTimerRef.current !== null) {
      window.clearTimeout(widthSaveTimerRef.current);
    }
    widthSaveTimerRef.current = window.setTimeout(() => {
      widthSaveTimerRef.current = null;
      void settingsBridge.updateDocumentContentWidth(clamped).catch(() => {});
    }, 180);
  }, []);

  const isDirty = content !== savedContent;
  const isDirtyRef = useRef(isDirty);
  isDirtyRef.current = isDirty;

  const contentRef = useRef(content);
  contentRef.current = content;

  const snapshotRef = useRef(snapshot);
  snapshotRef.current = snapshot;

  const showToast = useCallback((message: string) => {
    setSaveToast(message);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setSaveToast(null);
      toastTimerRef.current = null;
    }, 2400);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      if (widthSaveTimerRef.current !== null) {
        window.clearTimeout(widthSaveTimerRef.current);
      }
      if (widthBadgeTimerRef.current !== null) {
        window.clearTimeout(widthBadgeTimerRef.current);
      }
      widthDragCleanupRef.current?.();
      clearReadingDomHighlights();
      clearBlobUrlCache();
    };
  }, []);

  // Measure `<main>` width for symmetric content-column resize handles.
  useEffect(() => {
    const el = mainRef.current;
    if (!el) return;
    const measure = () => {
      const next = el.clientWidth;
      if (next > 0) setMainWidth(next);
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", measure);
      return () => window.removeEventListener("resize", measure);
    }
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (typeof width === "number" && Number.isFinite(width) && width > 0) {
        setMainWidth(width);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Sync persisted document content width & font size across windows.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let updatedByEvent = false;

    void Promise.resolve(
      settingsBridge.subscribeSettingsChanged((next) => {
        if (!active || !next) return;
        updatedByEvent = true;
        if (
          typeof next.documentContentWidth === "number" &&
          widthDraggingRef.current === null &&
          widthSaveTimerRef.current === null
        ) {
          setContentWidth(clampDocumentContentWidth(next.documentContentWidth));
        }
        if (
          typeof next.documentFontSize === "number" &&
          !isFontSavePending()
        ) {
          setDocumentFontSize(clampDocumentFontSize(next.documentFontSize));
        }
      })
    )
      .then((fn) => {
        if (active) unsub = fn;
        else fn();
      })
      .catch(() => {});

    void Promise.resolve(settingsBridge.getSettings())
      .then((next) => {
        if (!active || !next || updatedByEvent) return;
        if (
          !initialPrefsRef.current &&
          typeof next.documentContentWidth === "number" &&
          widthDraggingRef.current === null &&
          widthSaveTimerRef.current === null
        ) {
          setContentWidth(clampDocumentContentWidth(next.documentContentWidth));
        }
        if (
          !initialPrefsRef.current &&
          typeof next.documentFontSize === "number" &&
          !isFontSavePending()
        ) {
          setDocumentFontSize(clampDocumentFontSize(next.documentFontSize));
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      unsub?.();
    };
  }, [isFontSavePending]);

  // Fallback load if bootstrap was not injected (e.g. F5 reload or browser preview).
  useEffect(() => {
    if (snapshot) return;
    const label = initialLabelRef.current ?? "doc-preview";
    let active = true;
    void documentBridge
      .getState(label)
      .then((loaded) => {
        if (!active) return;
        setSnapshot(loaded);
        setContent(loaded.content);
        setSavedContent(loaded.content);
      })
      .catch((err) => {
        if (!active) return;
        setLoadError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      active = false;
    };
  }, [snapshot]);

  // Reveal hidden window after first painted frame.
  useEffect(() => {
    if (!snapshot && !loadError) return;
    if (revealedRef.current) return;
    let raf2 = 0;
    const raf1 = window.requestAnimationFrame(() => {
      raf2 = window.requestAnimationFrame(() => {
        if (revealedRef.current) return;
        revealedRef.current = true;
        void documentBridge.revealWindow().catch(() => {});
      });
    });
    return () => {
      window.cancelAnimationFrame(raf1);
      if (raf2) window.cancelAnimationFrame(raf2);
    };
  }, [snapshot, loadError]);

  // Sync window title with dirty state.
  useEffect(() => {
    if (!snapshot) return;
    const prefix = isDirty ? "• " : "";
    void documentBridge
      .setWindowTitle(`${prefix}${snapshot.fileName} — DayNote`)
      .catch(() => {});
  }, [snapshot, isDirty]);

  // Track maximized window state.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void documentBridge
      .isMaximized()
      .then((m) => {
        if (!disposed) setMaximized(m);
      })
      .catch(() => {});
    void documentBridge
      .subscribeResized((m) => {
        if (!disposed) setMaximized(m);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleSave = useCallback(async (): Promise<boolean> => {
    const current = snapshotRef.current;
    if (!current || current.readOnly || saving) return false;
    setSaving(true);
    setActionError(null);
    try {
      const textToSave = contentRef.current;
      await documentBridge.saveFile(current.windowLabel, textToSave);
      setSavedContent(textToSave);
      setExternalNotice(null);
      showToast(t("doc.savedToast"));
      return true;
    } catch (err) {
      setActionError(
        err instanceof Error ? err.message : String(err)
      );
      return false;
    } finally {
      setSaving(false);
    }
  }, [saving, showToast, t]);

  const handleReloadFromDisk = useCallback(async () => {
    const current = snapshotRef.current;
    if (!current) return;
    setActionError(null);
    try {
      const reloaded = await documentBridge.reloadFile(current.windowLabel);
      setSnapshot(reloaded);
      setContent(reloaded.content);
      setSavedContent(reloaded.content);
      setExternalNotice(null);
      showToast(t("doc.reloadedToast"));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  }, [showToast, t]);

  const handleRequestClose = useCallback(() => {
    if (!isDirtyRef.current) {
      void documentBridge.forceCloseWindow().catch(() => {});
      return;
    }
    setConfirmCloseOpen(true);
  }, []);

  const handleSaveAndClose = useCallback(async () => {
    const ok = await handleSave();
    if (ok) {
      setConfirmCloseOpen(false);
      await documentBridge.forceCloseWindow().catch(() => {});
    }
  }, [handleSave]);

  const handleDiscardAndClose = useCallback(() => {
    setConfirmCloseOpen(false);
    void documentBridge.forceCloseWindow().catch(() => {});
  }, []);

  // Subscribe to external file changes, OS close requests, and dropped `.md` files.
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    void documentBridge
      .subscribeExternalChanged((payload) => {
        if (disposed) return;
        const current = snapshotRef.current;
        if (!current || payload.windowLabel !== current.windowLabel) return;
        if (payload.deleted) {
          setExternalNotice("deleted");
          return;
        }
        if (!isDirtyRef.current && payload.content !== null) {
          setContent(payload.content);
          setSavedContent(payload.content);
          setExternalNotice(null);
          showToast(t("doc.externalSyncedToast"));
        } else {
          setExternalNotice("modified");
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });

    void documentBridge
      .subscribeCloseRequested(() => {
        if (!disposed) handleRequestClose();
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });

    void documentBridge
      .subscribeFlushAndClose(() => {
        if (disposed) return;
        void (async () => {
          const current = snapshotRef.current;
          if (current && !current.readOnly && isDirtyRef.current) {
            try {
              const textToSave = contentRef.current;
              await documentBridge.saveFile(current.windowLabel, textToSave);
              if (!disposed) {
                setSavedContent(textToSave);
              }
            } catch {
              // Best effort flush before update restart.
            }
          }
          await documentBridge.forceCloseWindow().catch(() => {});
        })();
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });

    void syncBridge
      .subscribeFlushBeforeExit(() => {
        if (disposed) return;
        const current = snapshotRef.current;
        if (!current || current.readOnly || !isDirtyRef.current) return;
        const textToSave = contentRef.current;
        void documentBridge
          .saveFile(current.windowLabel, textToSave)
          .then(() => {
            if (!disposed) {
              setSavedContent(textToSave);
            }
          })
          .catch(() => {});
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });

    void documentBridge
      .subscribeFileDrop((paths) => {
        if (disposed) return;
        for (const p of paths) {
          if (/\.(md|markdown)$/i.test(p)) {
            void documentBridge.openFile(p).catch(() => {});
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });

    return () => {
      disposed = true;
      for (const fn of unlisteners) fn();
    };
  }, [handleRequestClose, showToast, t]);

  // Live-mode matches derived from content.
  const liveMatches = useMemo(() => {
    if (!findOpen || mode !== "live" || !findQuery) return [];
    return findAllMatches(content, findQuery, caseSensitive);
  }, [findOpen, mode, content, findQuery, caseSensitive]);

  const effectiveMatchCount =
    mode === "live" ? liveMatches.length : readingMatchCount;

  // Keep activeMatchIdx within bounds whenever matches change.
  useEffect(() => {
    if (!findOpen || !findQuery || effectiveMatchCount === 0) {
      setActiveMatchIdx(-1);
      return;
    }
    setActiveMatchIdx((prev) => {
      if (prev < 0) return 0;
      if (prev >= effectiveMatchCount) return effectiveMatchCount - 1;
      return prev;
    });
  }, [findOpen, findQuery, effectiveMatchCount]);

  // Apply Live-mode CodeMirror search highlight decorations.
  useEffect(() => {
    const view = viewRef.current;
    if (!view || mode !== "live") return;
    if (!findOpen || !findQuery || liveMatches.length === 0) {
      view.dispatch({
        effects: setSearchHighlightsEffect.of({ matches: [], activeIndex: -1 }),
      });
      return;
    }
    const idx =
      activeMatchIdx >= 0 && activeMatchIdx < liveMatches.length
        ? activeMatchIdx
        : 0;
    view.dispatch({
      effects: setSearchHighlightsEffect.of({
        matches: liveMatches,
        activeIndex: idx,
      }),
    });
  }, [findOpen, mode, findQuery, liveMatches, activeMatchIdx]);

  // Apply Reading-mode CSS Highlight API search ranges.
  useEffect(() => {
    if (mode !== "reading" || !findOpen || !findQuery) {
      readingRangesRef.current = [];
      setReadingMatchCount(0);
      clearReadingDomHighlights();
      return;
    }
    const host = editorHostRef.current;
    if (!host) return;
    const readingRoot = host.querySelector<HTMLElement>(".dme-reading") ?? host;
    const ranges = findReadingDomRanges(readingRoot, findQuery, caseSensitive);
    readingRangesRef.current = ranges;
    setReadingMatchCount(ranges.length);
    const idx =
      ranges.length === 0
        ? -1
        : activeMatchIdx >= 0 && activeMatchIdx < ranges.length
          ? activeMatchIdx
          : 0;
    applyReadingDomHighlights(ranges, idx);
  }, [mode, findOpen, findQuery, caseSensitive, content, activeMatchIdx]);

  const scrollToMatch = useCallback(
    (idx: number) => {
      if (idx < 0) return;
      if (mode === "live") {
        const view = viewRef.current;
        const m = liveMatches[idx];
        if (!view || !m) return;
        view.dispatch({
          selection: { anchor: m.from, head: m.to },
          effects: [
            setSearchHighlightsEffect.of({
              matches: liveMatches,
              activeIndex: idx,
            }),
            EditorView.scrollIntoView(m.from, { y: "center" }),
          ],
        });
      } else {
        const range = readingRangesRef.current[idx];
        if (!range) return;
        applyReadingDomHighlights(readingRangesRef.current, idx);
        const parentEl =
          range.startContainer.nodeType === Node.ELEMENT_NODE
            ? (range.startContainer as HTMLElement)
            : range.startContainer.parentElement;
        parentEl?.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    },
    [mode, liveMatches]
  );

  const handleFindStep = useCallback(
    (delta: number) => {
      const next = wrapMatchIndex(activeMatchIdx, delta, effectiveMatchCount);
      if (next < 0) return;
      setActiveMatchIdx(next);
      scrollToMatch(next);
    },
    [activeMatchIdx, effectiveMatchCount, scrollToMatch]
  );

  const handleReplaceCurrent = useCallback(() => {
    if (mode !== "live" || snapshotRef.current?.readOnly) return;
    const view = viewRef.current;
    if (!view || liveMatches.length === 0) return;
    const idx =
      activeMatchIdx >= 0 && activeMatchIdx < liveMatches.length
        ? activeMatchIdx
        : 0;
    const target = liveMatches[idx];
    if (!target) return;
    view.dispatch({
      changes: { from: target.from, to: target.to, insert: replaceText },
      selection: { anchor: target.from + replaceText.length },
      scrollIntoView: true,
    });
  }, [mode, liveMatches, activeMatchIdx, replaceText]);

  const handleReplaceAll = useCallback(() => {
    if (mode !== "live" || snapshotRef.current?.readOnly) return;
    const view = viewRef.current;
    if (!view || liveMatches.length === 0) return;
    const count = liveMatches.length;
    view.dispatch({
      changes: liveMatches.map((m) => ({
        from: m.from,
        to: m.to,
        insert: replaceText,
      })),
    });
    showToast(t("doc.find.replacedAllToast", { count }));
  }, [mode, liveMatches, replaceText, showToast, t]);

  const openFindBar = useCallback(
    (withReplace: boolean) => {
      if (withReplace && mode === "reading") {
        setMode("live");
      }
      if (mode === "live" && viewRef.current) {
        const sel = viewRef.current.state.selection.main;
        if (!sel.empty && sel.to - sel.from <= 120) {
          const selected = viewRef.current.state.sliceDoc(sel.from, sel.to);
          if (!selected.includes("\n")) {
            setFindQuery(selected);
          }
        }
      }
      setFindOpen(true);
      setReplaceExpanded(withReplace);
      setFindFocusNonce((n) => n + 1);
    },
    [mode]
  );

  const closeFindBar = useCallback(() => {
    setFindOpen(false);
    clearReadingDomHighlights();
    if (mode === "live") {
      viewRef.current?.focus();
    }
  }, [mode]);

  const outlineItems = useMemo(() => buildDocumentOutline(content), [content]);
  const activeOutlineIdx = useMemo(
    () => findActiveOutlineIndex(outlineItems, visibleTopLine),
    [outlineItems, visibleTopLine]
  );

  useEffect(() => {
    if (!outlineOpen || activeOutlineIdx < 0) return;
    const el = outlineItemRefs.current.get(activeOutlineIdx);
    if (el && typeof el.scrollIntoView === "function") {
      el.scrollIntoView({ block: "nearest" });
    }
  }, [outlineOpen, activeOutlineIdx]);

  const handleSelectOutlineItem = useCallback((lineNumber: number) => {
    setVisibleTopLine(lineNumber);
    editorRef.current?.scrollToLine(lineNumber);
  }, []);

  // Global document keyboard shortcuts (Ctrl+S, Ctrl+F, Ctrl+H, Ctrl+E, Ctrl+Shift+O).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (confirmCloseOpen) {
        return;
      }
      const mod = event.ctrlKey || event.metaKey;
      if (!mod || event.altKey) return;
      const key = event.key.toLowerCase();
      if (event.shiftKey) {
        if (key === "o") {
          event.preventDefault();
          setOutlineOpen((prev) => !prev);
        }
        return;
      }
      if (key === "s") {
        event.preventDefault();
        void handleSave();
      } else if (key === "f") {
        event.preventDefault();
        openFindBar(false);
      } else if (key === "h") {
        event.preventDefault();
        openFindBar(true);
      } else if (key === "e") {
        event.preventDefault();
        setMode((prev) => (prev === "live" ? "reading" : "live"));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmCloseOpen, handleSave, openFindBar]);

  const extraExtensions = useMemo(
    () => [createViewCaptureExtension(viewRef), createSearchHighlightExtension()],
    []
  );

  const handleUploadImage = useCallback(
    async (file: File) => {
      const current = snapshotRef.current;
      if (!current || current.readOnly) return null;
      if (file.size > MAX_LOCAL_IMAGE_BYTES) {
        setActionError(t("note.imageTooLargeLocalLimit"));
        return null;
      }
      return runWithImagePasteLimit(async () => {
        try {
          const buffer = await file.arrayBuffer();
          const res = await documentBridge.savePastedImage(
            current.windowLabel,
            file.type || "image/png",
            new Uint8Array(buffer)
          );
          return { refPath: res.relPath };
        } catch (err) {
          setActionError(err instanceof Error ? err.message : String(err));
          return null;
        }
      });
    },
    [t]
  );

  const handleResolveImageSrc = useCallback(async (src: string) => {
    const current = snapshotRef.current;
    if (!current) return null;
    try {
      const resolved = await documentBridge.readImage(current.windowLabel, src);
      return adaptResolvedImageSrc(resolved);
    } catch {
      return null;
    }
  }, []);

  const handleOpenLink = useCallback((url: string) => {
    const trimmed = url.trim();
    if (/^https?:\/\//i.test(trimmed)) {
      void noteBridge.openExternalUrl(trimmed).catch(() => {});
      return;
    }
    const current = snapshotRef.current;
    if (!current) return;
    const localMd = resolveRelativeMarkdownPath(current.parentDir, trimmed);
    if (localMd) {
      void documentBridge.openFile(localMd).catch(() => {});
    }
  }, []);

  const handleWidthResizePointerDown = useCallback(
    (side: "left" | "right", event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return;
      event.preventDefault();
      widthDragCleanupRef.current?.();

      const startX = event.clientX;
      const horizontalPadding = 64;
      const maxAtStart = Math.min(
        MAX_DOCUMENT_CONTENT_WIDTH,
        Math.max(
          MIN_DOCUMENT_CONTENT_WIDTH,
          Math.floor(mainWidthRef.current - horizontalPadding)
        )
      );
      const startWidth = Math.min(contentWidthRef.current, maxAtStart);
      let latestWidth = startWidth;
      setWidthDragging(side);
      showWidthBadge(startWidth, false);

      const onPointerMove = (moveEvent: PointerEvent) => {
        const outwardDelta =
          side === "right"
            ? moveEvent.clientX - startX
            : startX - moveEvent.clientX;
        const maxNow = Math.min(
          MAX_DOCUMENT_CONTENT_WIDTH,
          Math.max(
            MIN_DOCUMENT_CONTENT_WIDTH,
            Math.floor(mainWidthRef.current - horizontalPadding)
          )
        );
        const nextWidth = Math.round(
          Math.min(
            maxNow,
            Math.max(MIN_DOCUMENT_CONTENT_WIDTH, startWidth + 2 * outwardDelta)
          )
        );
        latestWidth = nextWidth;
        setContentWidth(nextWidth);
        showWidthBadge(nextWidth, false);
      };

      const finish = () => {
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", finish);
        window.removeEventListener("pointercancel", finish);
        widthDragCleanupRef.current = null;
        setWidthDragging(null);
        showWidthBadge(latestWidth, true);
        persistContentWidth(latestWidth);
      };

      widthDragCleanupRef.current = finish;
      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", finish);
      window.addEventListener("pointercancel", finish);
    },
    [persistContentWidth, showWidthBadge]
  );

  const handleWidthResizeReset = useCallback(() => {
    setContentWidth(DEFAULT_DOCUMENT_CONTENT_WIDTH);
    showWidthBadge(DEFAULT_DOCUMENT_CONTENT_WIDTH, true);
    persistContentWidth(DEFAULT_DOCUMENT_CONTENT_WIDTH);
  }, [persistContentWidth, showWidthBadge]);

  // Re-measure editor layout & preserve scroll anchor whenever font size or content width changes.
  // useLayoutEffect arms the scroll guard synchronously before paint/clamp events fire.
  const layoutMeasureReadyRef = useRef(false);
  useLayoutEffect(() => {
    if (!layoutMeasureReadyRef.current) {
      layoutMeasureReadyRef.current = true;
      return;
    }
    editorRef.current?.requestMeasure({ preserveScroll: true });
  }, [documentFontSize, contentWidth]);

  const effectiveWin10Frame = win10Css && !maximized;

  const editorStyle = useMemo(
    () =>
      ({
        ...DOC_EDITOR_VARS,
        "--dn-doc-content-width": `${contentWidth}px`,
        "--dn-font-size": `${documentFontSize}px`,
      }) as CSSProperties,
    [contentWidth, documentFontSize]
  );

  const horizontalPad = 64;
  const maxViewportContentWidth = Math.max(0, mainWidth - horizontalPad);
  const showResizeHandles =
    Boolean(snapshot) && maxViewportContentWidth >= MIN_DOCUMENT_CONTENT_WIDTH;
  const effectiveColumnWidth = showResizeHandles
    ? Math.min(contentWidth, maxViewportContentWidth)
    : maxViewportContentWidth;
  const leftHandleCenter = Math.max(
    10,
    (mainWidth - effectiveColumnWidth) / 2 - 12
  );
  const rightHandleCenter = Math.min(
    mainWidth - 16,
    (mainWidth + effectiveColumnWidth) / 2 + 12
  );
  const floatingBadge = widthBadge ?? fontBadge;

  const outlineShortcut = formatShortcutLabel("CommandOrControl+Shift+O");
  const toggleModeShortcut = formatShortcutLabel("CommandOrControl+E");
  const findShortcut = formatShortcutLabel("CommandOrControl+F");
  const saveShortcut = formatShortcutLabel("CommandOrControl+S");

  return (
    <Win10FrameWrapper win10Frame={effectiveWin10Frame}>
      <div
        className={`relative flex h-full w-full flex-col overflow-hidden ${
          effectiveWin10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: DOC_THEME.bg,
          color: DOC_THEME.text,
          borderColor: effectiveWin10Frame ? DOC_THEME.borderStrong : undefined,
        }}
      >
        {/* Frameless document title bar */}
        <header
          data-tauri-drag-region
          onDoubleClick={() => {
            if (isTauriRuntime()) {
              void documentBridge.toggleMaximizeWindow().then(setMaximized).catch(() => {});
            }
          }}
          className="flex h-11 shrink-0 select-none items-center justify-between gap-2 border-b pl-3.5 pr-2"
          style={{
            backgroundColor: DOC_THEME.headerBg,
            borderColor: DOC_THEME.border,
          }}
        >
          {/* Left: Outline toggle + File identity */}
          <div
            data-tauri-drag-region
            className="flex min-w-0 flex-1 items-center gap-2"
          >
            <Tooltip
              content={
                outlineOpen ? t("doc.outline.hide") : t("doc.outline.show")
              }
              shortcut={outlineShortcut}
              align="start"
            >
              <button
                type="button"
                aria-label={
                  outlineOpen ? t("doc.outline.hide") : t("doc.outline.show")
                }
                aria-pressed={outlineOpen}
                onDoubleClick={(e) => e.stopPropagation()}
                onClick={() => setOutlineOpen((prev) => !prev)}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition ${
                  outlineOpen
                    ? "bg-[#E8844E]/15 text-[#C86430]"
                    : "text-[#7A725A] hover:bg-black/5 hover:text-[#23201A]"
                }`}
              >
                <ListTree className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
            <FileText
              className="h-4 w-4 shrink-0"
              style={{ color: DOC_THEME.accent }}
            />
            <Tooltip
              content={snapshot?.filePath ?? ""}
              align="start"
            >
              <div
                data-tauri-drag-region
                className="flex min-w-0 items-center gap-1.5"
              >
                <span className="truncate text-[13px] font-semibold tracking-tight">
                  {snapshot?.fileName ?? t("doc.loading")}
                </span>
                {isDirty && (
                  <span
                    role="img"
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{ backgroundColor: DOC_THEME.accent }}
                    aria-label={t("doc.unsaved")}
                  />
                )}
                {snapshot?.readOnly && (
                  <span
                    className="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                    style={{
                      backgroundColor: "rgba(122, 114, 90, 0.14)",
                      color: DOC_THEME.muted,
                    }}
                  >
                    {t("doc.readOnlyBadge")}
                  </span>
                )}
              </div>
            </Tooltip>

            {snapshot && (
              <Tooltip content={t("doc.revealInFolder")}>
                <button
                  type="button"
                  aria-label={t("doc.revealInFolder")}
                  onClick={() =>
                    void documentBridge
                      .revealInFolder(snapshot.windowLabel)
                      .catch(() => {})
                  }
                  className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            )}
          </div>

          {/* Right: Mode switch, Find, Save, Window controls */}
          <div className="flex shrink-0 items-center gap-1.5">
            {saveToast && (
              <span
                className="mr-1 hidden items-center gap-1 text-[11px] font-medium sm:inline-flex"
                style={{ color: "#047857" }}
              >
                <Check className="h-3 w-3" />
                {saveToast}
              </span>
            )}

            {/* Edit / Reading segmented control */}
            <div
              role="group"
              aria-label={t("doc.modeSwitchAria")}
              className="inline-flex h-7 items-center gap-0.5 rounded-lg border p-0.5"
              style={{
                backgroundColor: "rgba(35, 32, 26, 0.075)",
                borderColor: DOC_THEME.borderStrong,
              }}
            >
              <Tooltip content={t("doc.modeEdit")} shortcut={toggleModeShortcut}>
                <button
                  type="button"
                  aria-pressed={mode === "live"}
                  onClick={() => setMode("live")}
                  className={`inline-flex h-6 items-center gap-1 rounded-md px-2 text-[11.5px] transition ${
                    mode === "live"
                      ? "bg-[#FDFCF8] font-semibold text-[#23201A] ring-1 ring-[#D6CEB8]/90 shadow-[0_1px_2px_rgba(35,32,26,0.14)]"
                      : "font-medium text-[#6B634E] hover:bg-white/40 hover:text-[#23201A]"
                  }`}
                >
                  <PencilLine
                    className={`h-3 w-3 ${
                      mode === "live" ? "text-[#E8844E]" : ""
                    }`}
                  />
                  <span>{t("doc.modeEdit")}</span>
                </button>
              </Tooltip>
              <Tooltip content={t("doc.modeReading")} shortcut={toggleModeShortcut}>
                <button
                  type="button"
                  aria-pressed={mode === "reading"}
                  onClick={() => setMode("reading")}
                  className={`inline-flex h-6 items-center gap-1 rounded-md px-2 text-[11.5px] transition ${
                    mode === "reading"
                      ? "bg-[#FDFCF8] font-semibold text-[#23201A] ring-1 ring-[#D6CEB8]/90 shadow-[0_1px_2px_rgba(35,32,26,0.14)]"
                      : "font-medium text-[#6B634E] hover:bg-white/40 hover:text-[#23201A]"
                  }`}
                >
                  <BookOpen
                    className={`h-3 w-3 ${
                      mode === "reading" ? "text-[#E8844E]" : ""
                    }`}
                  />
                  <span>{t("doc.modeReading")}</span>
                </button>
              </Tooltip>
            </div>

            <Tooltip content={t("doc.findButton")} shortcut={findShortcut}>
              <button
                type="button"
                aria-label={t("doc.findButton")}
                onClick={() => openFindBar(false)}
                className={`flex h-7 w-7 items-center justify-center rounded-lg transition ${
                  findOpen
                    ? "bg-[#E8844E]/15 text-[#C86430]"
                    : "text-[#7A725A] hover:bg-black/5 hover:text-[#23201A]"
                }`}
              >
                <Search className="h-3.5 w-3.5" />
              </button>
            </Tooltip>

            {snapshot && !snapshot.readOnly && (
              <Tooltip content={t("doc.saveButton")} shortcut={saveShortcut}>
                <button
                  type="button"
                  aria-label={t("doc.saveButton")}
                  disabled={!isDirty || saving}
                  onClick={() => void handleSave()}
                  className={`inline-flex h-7 items-center gap-1 rounded-lg px-2 text-[11.5px] font-medium transition ${
                    isDirty
                      ? "bg-[#E8844E] text-white shadow-xs hover:bg-[#DD763F]"
                      : "text-[#8B8269] hover:bg-black/5 disabled:opacity-55"
                  }`}
                >
                  <Save className="h-3.5 w-3.5" />
                  <span className="hidden sm:inline">
                    {saving ? t("doc.saving") : t("doc.saveButton")}
                  </span>
                </button>
              </Tooltip>
            )}

            <div
              className="mx-1 h-4 w-px"
              style={{ backgroundColor: DOC_THEME.borderStrong }}
            />

            <button
              type="button"
              aria-label={t("doc.minimize")}
              onClick={() => void documentBridge.minimizeWindow().catch(() => {})}
              className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-black/6 hover:text-[#23201A]"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              aria-label={maximized ? t("doc.restore") : t("doc.maximize")}
              onClick={() =>
                void documentBridge
                  .toggleMaximizeWindow()
                  .then(setMaximized)
                  .catch(() => {})
              }
              className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-black/6 hover:text-[#23201A]"
            >
              {maximized ? (
                <Copy className="h-3 w-3" />
              ) : (
                <Square className="h-3 w-3" />
              )}
            </button>
            <button
              type="button"
              aria-label={t("common.close")}
              onClick={handleRequestClose}
              className="flex h-7 w-7 items-center justify-center rounded-lg text-[#7A725A] transition hover:bg-[#DC2626]/12 hover:text-[#B91C1C]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </header>

        {/* External change or error banners */}
        {externalNotice && (
          <div
            className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-2 text-xs"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.11)",
              borderColor: "rgba(232, 132, 78, 0.28)",
              color: "#8A4A24",
            }}
          >
            <div className="flex items-center gap-2">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              <span>
                {externalNotice === "deleted"
                  ? t("doc.externalDeletedBanner")
                  : t("doc.externalModifiedBanner")}
              </span>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              {externalNotice === "modified" && (
                <button
                  type="button"
                  onClick={() => void handleReloadFromDisk()}
                  className="inline-flex h-6 items-center gap-1 rounded-md bg-[#E8844E] px-2 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
                >
                  <RefreshCw className="h-3 w-3" />
                  {t("doc.reload")}
                </button>
              )}
              <button
                type="button"
                onClick={() => setExternalNotice(null)}
                className="inline-flex h-6 items-center rounded-md px-2 text-[11px] font-medium hover:bg-black/5"
              >
                {t("doc.dismiss")}
              </button>
            </div>
          </div>
        )}

        {actionError && (
          <div
            className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-1.5 text-xs"
            style={{
              backgroundColor: "rgba(220, 38, 38, 0.08)",
              borderColor: "rgba(220, 38, 38, 0.22)",
              color: "#B91C1C",
            }}
          >
            <span className="truncate">{actionError}</span>
            <button
              type="button"
              onClick={() => setActionError(null)}
              className="rounded p-0.5 hover:bg-black/5"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        {/* Body: collapsible left outline sidebar + main document canvas */}
        <div className="relative flex min-h-0 flex-1 overflow-hidden">
          {outlineOpen && (
            <aside
              aria-label={t("doc.outline.title")}
              className="flex w-[228px] shrink-0 flex-col border-r select-none"
              style={{
                backgroundColor: "#F8F5EC",
                borderColor: DOC_THEME.border,
              }}
            >
              <div
                className="flex h-9 shrink-0 items-center justify-between border-b px-3"
                style={{ borderColor: DOC_THEME.border }}
              >
                <div className="flex min-w-0 items-center gap-1.5">
                  <ListTree
                    className="h-3.5 w-3.5 shrink-0"
                    style={{ color: DOC_THEME.muted }}
                  />
                  <span
                    className="truncate text-[11.5px] font-semibold tracking-wide"
                    style={{ color: DOC_THEME.muted }}
                  >
                    {t("doc.outline.title")}
                  </span>
                  {outlineItems.length > 0 && (
                    <span
                      className="rounded-full px-1.5 font-mono text-[10px] font-medium"
                      style={{
                        backgroundColor: "rgba(122, 114, 90, 0.12)",
                        color: DOC_THEME.muted,
                      }}
                    >
                      {outlineItems.length}
                    </span>
                  )}
                </div>
                <Tooltip
                  content={t("doc.outline.hide")}
                  shortcut={outlineShortcut}
                >
                  <button
                    type="button"
                    aria-label={t("doc.outline.hide")}
                    onClick={() => setOutlineOpen(false)}
                    className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
                  >
                    <PanelLeftClose className="h-3.5 w-3.5" />
                  </button>
                </Tooltip>
              </div>

              <nav
                aria-label={t("doc.outline.title")}
                className="min-h-0 flex-1 overflow-y-auto px-2 py-2 [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-black/[0.12] hover:[&::-webkit-scrollbar-thumb]:bg-black/[0.22]"
              >
                {outlineItems.length === 0 ? (
                  <div
                    className="flex h-full min-h-[120px] items-center justify-center px-3 text-center text-[12px]"
                    style={{ color: DOC_THEME.faint }}
                  >
                    {t("doc.outline.empty")}
                  </div>
                ) : (
                  <ul className="space-y-0.5">
                    {outlineItems.map((item, idx) => {
                      const isActive = idx === activeOutlineIdx;
                      const indentPx = 10 + Math.min(item.depth, 5) * 12;
                      return (
                        <li key={item.fingerprint} className="flex">
                          <Tooltip
                            content={item.text}
                            side="right"
                            align="start"
                            shrinkable
                            wrapperClassName="w-full"
                          >
                            <button
                              type="button"
                              ref={(el) => {
                                if (el) outlineItemRefs.current.set(idx, el);
                                else outlineItemRefs.current.delete(idx);
                              }}
                              aria-current={isActive ? "location" : undefined}
                              onClick={() =>
                                handleSelectOutlineItem(item.lineNumber)
                              }
                              className={`relative flex w-full min-w-0 items-center rounded-md py-1.5 pr-2 text-left text-[12.5px] leading-snug transition ${
                                isActive
                                  ? "bg-[#E8844E]/12 font-semibold text-[#23201A]"
                                  : "text-[#5C5543] hover:bg-black/[0.045] hover:text-[#23201A]"
                              }`}
                              style={{ paddingLeft: `${indentPx}px` }}
                            >
                              {isActive && (
                                <span
                                  aria-hidden="true"
                                  className="absolute bottom-1.5 left-1 top-1.5 w-[2.5px] rounded-full"
                                  style={{ backgroundColor: DOC_THEME.accent }}
                                />
                              )}
                              <span className="truncate">{item.text}</span>
                            </button>
                          </Tooltip>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </nav>
            </aside>
          )}

          {/* Main document canvas */}
          <main
            ref={mainRef}
            className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
          >
          {findOpen && (
            <DocumentFindBar
              query={findQuery}
              onQueryChange={(next) => {
                setFindQuery(next);
                setActiveMatchIdx(next ? 0 : -1);
              }}
              replacement={replaceText}
              onReplacementChange={setReplaceText}
              caseSensitive={caseSensitive}
              onToggleCaseSensitive={() => setCaseSensitive((v) => !v)}
              replaceExpanded={replaceExpanded}
              onToggleReplaceExpanded={() => setReplaceExpanded((v) => !v)}
              canReplace={mode === "live" && !snapshot?.readOnly}
              matchCount={effectiveMatchCount}
              activeIndex={activeMatchIdx}
              onPrev={() => handleFindStep(-1)}
              onNext={() => handleFindStep(1)}
              onReplaceCurrent={handleReplaceCurrent}
              onReplaceAll={handleReplaceAll}
              onClose={closeFindBar}
              focusNonce={findFocusNonce}
              containerRef={mainRef}
            />
          )}

          {!snapshot ? (
            <div
              className="flex h-full items-center justify-center px-6 text-xs"
              style={{ color: DOC_THEME.muted }}
            >
              {loadError ? t("doc.loadFailed", { error: loadError }) : t("doc.loading")}
            </div>
          ) : (
            <div
              ref={editorHostRef}
              data-theme="light"
              className="dn-editor-host dn-doc-editor flex h-full min-h-0 w-full flex-1 flex-col overflow-hidden"
              style={editorStyle}
            >
              <ObsidianMarkdownEditor
                ref={editorRef}
                value={content}
                onChange={setContent}
                mode={mode}
                readOnly={snapshot.readOnly}
                allowSvgImages={true}
                showTodoFab={false}
                labels={editorLabels}
                onOpenLink={handleOpenLink}
                resolveImageSrc={handleResolveImageSrc}
                onUploadImage={snapshot.readOnly ? undefined : handleUploadImage}
                onVisibleLineChange={setVisibleTopLine}
                extraExtensions={extraExtensions}
              />
            </div>
          )}

          {/* Symmetric left/right content-width drag handles */}
          {showResizeHandles && (
            <>
              <div
                className="absolute bottom-6 top-6 z-20 flex w-3.5"
                style={{ left: `calc(${leftHandleCenter}px - 0.4375rem)` }}
              >
                <Tooltip
                  content={t("doc.resizeWidthHint")}
                  side="right"
                  disabled={widthDragging !== null}
                  wrapperClassName="h-full w-full"
                >
                  <div
                    role="separator"
                    aria-orientation="vertical"
                    aria-label={t("doc.resizeWidthHint")}
                    onPointerDown={(e) => handleWidthResizePointerDown("left", e)}
                    onDoubleClick={handleWidthResizeReset}
                    className="group flex h-full w-full cursor-ew-resize items-center justify-center select-none"
                  >
                    <div
                      className={`h-14 w-[3px] rounded-full transition-all duration-150 ${
                        widthDragging
                          ? "bg-[#E8844E] opacity-90"
                          : "bg-[#B5AC94] opacity-0 group-hover:opacity-75"
                      }`}
                    />
                  </div>
                </Tooltip>
              </div>
              <div
                className="absolute bottom-6 top-6 z-20 flex w-3.5"
                style={{ left: `calc(${rightHandleCenter}px - 0.4375rem)` }}
              >
                <Tooltip
                  content={t("doc.resizeWidthHint")}
                  side="left"
                  disabled={widthDragging !== null}
                  wrapperClassName="h-full w-full"
                >
                  <div
                    role="separator"
                    aria-orientation="vertical"
                    aria-label={t("doc.resizeWidthHint")}
                    onPointerDown={(e) => handleWidthResizePointerDown("right", e)}
                    onDoubleClick={handleWidthResizeReset}
                    className="group flex h-full w-full cursor-ew-resize items-center justify-center select-none"
                  >
                    <div
                      className={`h-14 w-[3px] rounded-full transition-all duration-150 ${
                        widthDragging
                          ? "bg-[#E8844E] opacity-90"
                          : "bg-[#B5AC94] opacity-0 group-hover:opacity-75"
                      }`}
                    />
                  </div>
                </Tooltip>
              </div>
            </>
          )}

          {/* Transient width / font-size pill */}
          {floatingBadge && (
            <div
              aria-live="polite"
              className="pointer-events-none absolute bottom-4 right-5 z-30 rounded-full border px-2.5 py-0.5 font-mono text-[11px] font-medium shadow-sm backdrop-blur-xs"
              style={{
                backgroundColor: "rgba(253, 252, 248, 0.92)",
                borderColor: DOC_THEME.borderStrong,
                color: DOC_THEME.text,
              }}
            >
              {floatingBadge}
            </div>
          )}
          </main>

          {/* Unsaved changes close confirmation dialog (scoped to document body so titlebar stays accessible) */}
          <ModalShell
            open={confirmCloseOpen}
            onClose={() => setConfirmCloseOpen(false)}
            positioning="absolute"
            zIndexClass="z-40"
            isDismissible={!saving}
            ariaLabelledBy={unsavedDialogTitleId}
            ariaDescribedBy={unsavedDialogDescId}
            panelClassName="w-full max-w-sm rounded-xl border p-4 shadow-xl"
            panelStyle={{
              backgroundColor: DOC_THEME.bg,
              borderColor: DOC_THEME.borderStrong,
              color: DOC_THEME.text,
            }}
          >
            <div id={unsavedDialogTitleId} className="text-[14px] font-semibold">
              {t("doc.unsavedDialogTitle")}
            </div>
            <p
              id={unsavedDialogDescId}
              className="mt-1.5 text-xs leading-relaxed"
              style={{ color: DOC_THEME.muted }}
            >
              {t("doc.unsavedDialogDesc", {
                name: snapshot?.fileName ?? "",
              })}
            </p>
            <div className="mt-4 flex items-center justify-end gap-2">
              <button
                type="button"
                disabled={saving}
                onClick={() => setConfirmCloseOpen(false)}
                className="inline-flex h-8 items-center rounded-lg px-3 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-50"
              >
                {t("common.cancel")}
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={handleDiscardAndClose}
                className="inline-flex h-8 items-center rounded-lg border px-3 text-xs font-medium transition hover:bg-black/5 disabled:opacity-50"
                style={{
                  borderColor: DOC_THEME.borderStrong,
                  color: "#B91C1C",
                }}
              >
                {t("doc.discardChanges")}
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void handleSaveAndClose()}
                className="inline-flex h-8 items-center rounded-lg bg-[#E8844E] px-3.5 text-xs font-semibold text-white shadow-xs transition hover:bg-[#DD763F] disabled:opacity-60"
              >
                {t("doc.saveAndClose")}
              </button>
            </div>
          </ModalShell>
        </div>
      </div>
    </Win10FrameWrapper>
  );
}
