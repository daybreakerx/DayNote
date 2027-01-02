import { EditorView } from "@codemirror/view";
import type { EditorMode } from "@daybreakerx/markdown-editor/react";
import { type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  applyReadingDomHighlights,
  clearReadingDomHighlights,
  findAllMatches,
  findReadingDomRanges,
  setSearchHighlightsEffect,
  wrapMatchIndex,
} from "../../lib/documentSearch";
import { useI18n } from "../../lib/i18n";

export interface UseDocumentFindReplaceOptions {
  content: string;
  mode: EditorMode;
  onSwitchToLiveMode: () => void;
  readOnly: boolean;
  shortcutsDisabled: boolean;
  viewRef: RefObject<EditorView | null>;
  editorHostRef: RefObject<HTMLDivElement | null>;
  showToast: (message: string) => void;
}

export function useDocumentFindReplace({
  content,
  mode,
  onSwitchToLiveMode,
  readOnly,
  shortcutsDisabled,
  viewRef,
  editorHostRef,
  showToast,
}: UseDocumentFindReplaceOptions) {
  const { t } = useI18n();

  const [findOpen, setFindOpen] = useState(false);
  const [findFocusNonce, setFindFocusNonce] = useState(0);
  const [findQuery, setFindQuery] = useState("");
  const [replaceText, setReplaceText] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [replaceExpanded, setReplaceExpanded] = useState(false);
  const [activeMatchIdx, setActiveMatchIdx] = useState(-1);
  const [readingMatchCount, setReadingMatchCount] = useState(0);

  const readingRangesRef = useRef<Range[]>([]);

  useEffect(() => {
    return () => {
      clearReadingDomHighlights();
    };
  }, []);

  // Live-mode matches derived from content.
  const liveMatches = useMemo(() => {
    if (!findOpen || mode !== "live" || !findQuery) return [];
    return findAllMatches(content, findQuery, caseSensitive);
  }, [findOpen, mode, content, findQuery, caseSensitive]);

  const effectiveMatchCount = mode === "live" ? liveMatches.length : readingMatchCount;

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
    const idx = activeMatchIdx >= 0 && activeMatchIdx < liveMatches.length ? activeMatchIdx : 0;
    view.dispatch({
      effects: setSearchHighlightsEffect.of({
        matches: liveMatches,
        activeIndex: idx,
      }),
    });
  }, [findOpen, mode, findQuery, liveMatches, activeMatchIdx, viewRef]);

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
  }, [mode, findOpen, findQuery, caseSensitive, content, activeMatchIdx, editorHostRef]);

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
    [mode, liveMatches, viewRef]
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
    if (mode !== "live" || readOnly) return;
    const view = viewRef.current;
    if (!view || liveMatches.length === 0) return;
    const idx = activeMatchIdx >= 0 && activeMatchIdx < liveMatches.length ? activeMatchIdx : 0;
    const target = liveMatches[idx];
    if (!target) return;
    view.dispatch({
      changes: { from: target.from, to: target.to, insert: replaceText },
      selection: { anchor: target.from + replaceText.length },
      scrollIntoView: true,
    });
  }, [mode, readOnly, liveMatches, activeMatchIdx, replaceText, viewRef]);

  const handleReplaceAll = useCallback(() => {
    if (mode !== "live" || readOnly) return;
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
  }, [mode, readOnly, liveMatches, replaceText, showToast, t, viewRef]);

  const openFindBar = useCallback(
    (withReplace: boolean) => {
      if (withReplace && mode === "reading") {
        onSwitchToLiveMode();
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
    [mode, onSwitchToLiveMode, viewRef]
  );

  const closeFindBar = useCallback(() => {
    setFindOpen(false);
    clearReadingDomHighlights();
    if (mode === "live") {
      viewRef.current?.focus();
    }
  }, [mode, viewRef]);

  const handleQueryChange = useCallback((next: string) => {
    setFindQuery(next);
    setActiveMatchIdx(next ? 0 : -1);
  }, []);

  const handleToggleCaseSensitive = useCallback(() => {
    setCaseSensitive((v) => !v);
  }, []);

  const handleToggleReplaceExpanded = useCallback(() => {
    setReplaceExpanded((v) => !v);
  }, []);

  // Find / Replace keyboard shortcuts (Ctrl+F, Ctrl+H).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (shortcutsDisabled) return;
      const mod = event.ctrlKey || event.metaKey;
      if (!mod || event.altKey || event.shiftKey) return;
      const key = event.key.toLowerCase();
      if (key === "f") {
        event.preventDefault();
        openFindBar(false);
      } else if (key === "h") {
        event.preventDefault();
        openFindBar(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [shortcutsDisabled, openFindBar]);

  return {
    findOpen,
    findFocusNonce,
    findQuery,
    replaceText,
    setReplaceText,
    caseSensitive,
    replaceExpanded,
    activeMatchIdx,
    effectiveMatchCount,
    openFindBar,
    closeFindBar,
    handleQueryChange,
    handleToggleCaseSensitive,
    handleToggleReplaceExpanded,
    handleFindStep,
    handleReplaceCurrent,
    handleReplaceAll,
  };
}
