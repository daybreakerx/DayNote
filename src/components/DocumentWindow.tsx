import type { EditorView } from "@codemirror/view";
import {
  type EditorMode,
  ObsidianMarkdownEditor,
  type ObsidianMarkdownEditorHandle,
} from "@daybreakerx/markdown-editor/react";
import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { documentBridge, noteBridge, telemetryBridge } from "../lib/bridge";
import { buildDocumentOutline, findActiveOutlineIndex } from "../lib/documentOutline";
import { createSearchHighlightExtension } from "../lib/documentSearch";
import { getEditorLabels, useI18n } from "../lib/i18n";
import { MAX_LOCAL_IMAGE_BYTES, runWithImagePasteLimit } from "../lib/imagePaste";
import { adaptResolvedImageSrc } from "../lib/resolveImageSrc";
import {
  isWin10CssFrame,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import { formatShortcutLabel } from "../types/settings";
import { DocumentFindBar } from "./document/DocumentFindBar";
import { DocumentHeader } from "./document/DocumentHeader";
import { DocumentOutlineSidebar } from "./document/DocumentOutlineSidebar";
import {
  DocumentFloatingBadge,
  DocumentStatusBanners,
  DocumentUnsavedCloseModal,
  DocumentWidthResizeHandles,
} from "./document/DocumentStatusOverlays";
import {
  createViewCaptureExtension,
  DOC_EDITOR_VARS,
  DOC_THEME,
  resolveRelativeMarkdownPath,
} from "./document/documentUtils";
import { useDocumentFindReplace } from "./document/useDocumentFindReplace";
import { useDocumentLifecycle } from "./document/useDocumentLifecycle";
import {
  computeResizeHandleLayout,
  useDocumentWidthResize,
  usePreserveDocumentScroll,
} from "./document/useDocumentWidthResize";

export function DocumentWindow() {
  const win10Css = isWin10CssFrame();
  useWin10TransparentDocument(win10Css);
  const { locale, t } = useI18n();
  const editorLabels = useMemo(() => getEditorLabels(locale), [locale]);
  const initialPrefsRef = useRef(documentBridge.consumePrefsBootstrap());

  const [mode, setMode] = useState<EditorMode>("live");
  const [outlineOpen, setOutlineOpen] = useState(false);
  const [visibleTopLine, setVisibleTopLine] = useState(1);

  const mainRef = useRef<HTMLElement | null>(null);
  const editorRef = useRef<ObsidianMarkdownEditorHandle | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const editorHostRef = useRef<HTMLDivElement | null>(null);

  const {
    contentWidth,
    mainWidth,
    widthDragging,
    widthBadge,
    syncContentWidthFromSettings,
    handleWidthResizePointerDown,
    handleWidthResizeReset,
  } = useDocumentWidthResize({
    mainRef,
    initialContentWidth: initialPrefsRef.current?.contentWidth,
  });

  const {
    snapshot,
    snapshotRef,
    content,
    setContent,
    isDirty,
    loadError,
    saving,
    saveToast,
    showToast,
    actionError,
    setActionError,
    externalNotice,
    setExternalNotice,
    confirmCloseOpen,
    setConfirmCloseOpen,
    maximized,
    setMaximized,
    documentFontSize,
    fontBadge,
    handleSave,
    handleReloadFromDisk,
    handleRequestClose,
    handleSaveAndClose,
    handleDiscardAndClose,
  } = useDocumentLifecycle({
    initialPrefs: initialPrefsRef.current,
    onSyncContentWidth: syncContentWidthFromSettings,
  });

  const modeRef = useRef(mode);
  modeRef.current = mode;

  const handleChangeMode = useCallback((nextMode: EditorMode) => {
    if (modeRef.current === nextMode) return;
    modeRef.current = nextMode;
    setMode(nextMode);
    void telemetryBridge.recordDocumentModeToggled(nextMode === "live" ? "edit" : "read");
  }, []);

  const handleToggleMode = useCallback(() => {
    handleChangeMode(modeRef.current === "live" ? "reading" : "live");
  }, [handleChangeMode]);

  const handleSwitchToLiveMode = useCallback(() => {
    setMode("live");
  }, []);

  const {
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
  } = useDocumentFindReplace({
    content,
    mode,
    onSwitchToLiveMode: handleSwitchToLiveMode,
    readOnly: Boolean(snapshot?.readOnly),
    shortcutsDisabled: confirmCloseOpen,
    viewRef,
    editorHostRef,
    showToast,
  });

  const outlineItems = useMemo(() => buildDocumentOutline(content), [content]);
  const activeOutlineIdx = useMemo(
    () => findActiveOutlineIndex(outlineItems, visibleTopLine),
    [outlineItems, visibleTopLine]
  );

  const handleSelectOutlineItem = useCallback((lineNumber: number) => {
    setVisibleTopLine(lineNumber);
    editorRef.current?.scrollToLine(lineNumber);
  }, []);

  // Global document keyboard shortcuts (Ctrl+S, Ctrl+E, Ctrl+Shift+O).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (confirmCloseOpen) return;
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
      } else if (key === "e") {
        event.preventDefault();
        handleToggleMode();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmCloseOpen, handleSave, handleToggleMode]);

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
    [setActionError, snapshotRef, t]
  );

  const handleResolveImageSrc = useCallback(
    async (src: string) => {
      const current = snapshotRef.current;
      if (!current) return null;
      try {
        const resolved = await documentBridge.readImage(current.windowLabel, src);
        return adaptResolvedImageSrc(resolved);
      } catch {
        return null;
      }
    },
    [snapshotRef]
  );

  const handleOpenLink = useCallback(
    (url: string) => {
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
    },
    [snapshotRef]
  );

  usePreserveDocumentScroll(editorRef, documentFontSize, contentWidth);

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

  const { showResizeHandles, leftHandleCenter, rightHandleCenter } = computeResizeHandleLayout(
    mainWidth,
    contentWidth,
    Boolean(snapshot)
  );
  const floatingBadge = widthBadge ?? fontBadge;

  const outlineShortcut = formatShortcutLabel("CommandOrControl+Shift+O");
  const toggleModeShortcut = formatShortcutLabel("CommandOrControl+E");
  const findShortcut = formatShortcutLabel("CommandOrControl+F");
  const saveShortcut = formatShortcutLabel("CommandOrControl+S");

  const handleRevealInFolder = useCallback(() => {
    const current = snapshotRef.current;
    if (!current) return;
    void documentBridge.revealInFolder(current.windowLabel).catch(() => {});
  }, [snapshotRef]);

  const handleMinimize = useCallback(() => {
    void documentBridge.minimizeWindow().catch(() => {});
  }, []);

  const handleToggleMaximize = useCallback(() => {
    void documentBridge
      .toggleMaximizeWindow()
      .then(setMaximized)
      .catch(() => {});
  }, [setMaximized]);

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
        <DocumentHeader
          snapshot={snapshot}
          isDirty={isDirty}
          saving={saving}
          saveToast={saveToast}
          mode={mode}
          outlineOpen={outlineOpen}
          findOpen={findOpen}
          maximized={maximized}
          outlineShortcut={outlineShortcut}
          toggleModeShortcut={toggleModeShortcut}
          findShortcut={findShortcut}
          saveShortcut={saveShortcut}
          onToggleOutline={() => setOutlineOpen((prev) => !prev)}
          onChangeMode={handleChangeMode}
          onOpenFind={() => openFindBar(false)}
          onSave={() => void handleSave()}
          onRevealInFolder={handleRevealInFolder}
          onMinimize={handleMinimize}
          onToggleMaximize={handleToggleMaximize}
          onRequestClose={handleRequestClose}
        />

        <DocumentStatusBanners
          externalNotice={externalNotice}
          actionError={actionError}
          onReloadFromDisk={() => void handleReloadFromDisk()}
          onDismissExternalNotice={() => setExternalNotice(null)}
          onDismissActionError={() => setActionError(null)}
        />

        {/* Body: collapsible left outline sidebar + main document canvas */}
        <div className="relative flex min-h-0 flex-1 overflow-hidden">
          {outlineOpen && (
            <DocumentOutlineSidebar
              items={outlineItems}
              activeIndex={activeOutlineIdx}
              outlineShortcut={outlineShortcut}
              onSelectHeading={handleSelectOutlineItem}
              onClose={() => setOutlineOpen(false)}
            />
          )}

          {/* Main document canvas */}
          <main
            ref={mainRef}
            className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
          >
            {findOpen && (
              <DocumentFindBar
                query={findQuery}
                onQueryChange={handleQueryChange}
                replacement={replaceText}
                onReplacementChange={setReplaceText}
                caseSensitive={caseSensitive}
                onToggleCaseSensitive={handleToggleCaseSensitive}
                replaceExpanded={replaceExpanded}
                onToggleReplaceExpanded={handleToggleReplaceExpanded}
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
              <DocumentWidthResizeHandles
                leftHandleCenter={leftHandleCenter}
                rightHandleCenter={rightHandleCenter}
                widthDragging={widthDragging}
                onPointerDown={handleWidthResizePointerDown}
                onReset={handleWidthResizeReset}
              />
            )}

            {/* Transient width / font-size pill */}
            {floatingBadge && <DocumentFloatingBadge label={floatingBadge} />}
          </main>

          {/* Unsaved changes close confirmation dialog (scoped to document body so titlebar stays accessible) */}
          <DocumentUnsavedCloseModal
            open={confirmCloseOpen}
            saving={saving}
            fileName={snapshot?.fileName ?? ""}
            onCancel={() => setConfirmCloseOpen(false)}
            onDiscardAndClose={handleDiscardAndClose}
            onSaveAndClose={() => void handleSaveAndClose()}
          />
        </div>
      </div>
    </Win10FrameWrapper>
  );
}
