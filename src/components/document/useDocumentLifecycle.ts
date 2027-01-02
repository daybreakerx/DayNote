import { useCallback, useEffect, useRef, useState } from "react";
import { documentBridge, settingsBridge, syncBridge } from "../../lib/bridge";
import type { DocumentPrefsBootstrap } from "../../lib/bridge/documentBridge";
import { useEditorFontZoom } from "../../lib/fontZoom";
import { useI18n } from "../../lib/i18n";
import { clearBlobUrlCache } from "../../lib/resolveImageSrc";
import type { DocumentSnapshot } from "../../types/document";
import {
  clampDocumentFontSize,
  DEFAULT_DOCUMENT_FONT_SIZE,
  MAX_DOCUMENT_FONT_SIZE,
  MIN_DOCUMENT_FONT_SIZE,
} from "../../types/settings";
import { readQueryDocWindowLabel } from "./documentUtils";

export interface UseDocumentLifecycleOptions {
  initialPrefs: DocumentPrefsBootstrap | null;
  onSyncContentWidth: (width: number) => void;
}

export function useDocumentLifecycle({
  initialPrefs,
  onSyncContentWidth,
}: UseDocumentLifecycleOptions) {
  const { t } = useI18n();
  const initialLabelRef = useRef<string | null>(readQueryDocWindowLabel());
  const initialPrefsRef = useRef(initialPrefs);

  const [snapshot, setSnapshot] = useState<DocumentSnapshot | null>(() =>
    documentBridge.consumeBootstrap(initialLabelRef.current)
  );
  const [content, setContent] = useState<string>(() => snapshot?.content ?? "");
  const [savedContent, setSavedContent] = useState<string>(() => snapshot?.content ?? "");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveToast, setSaveToast] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [externalNotice, setExternalNotice] = useState<"modified" | "deleted" | null>(null);
  const [confirmCloseOpen, setConfirmCloseOpen] = useState(false);
  const [maximized, setMaximized] = useState(false);

  const [documentFontSize, setDocumentFontSize] = useState<number>(() =>
    initialPrefsRef.current?.fontSize
      ? clampDocumentFontSize(initialPrefsRef.current.fontSize)
      : DEFAULT_DOCUMENT_FONT_SIZE
  );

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
      clearBlobUrlCache();
    };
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
        if (typeof next.documentContentWidth === "number") {
          onSyncContentWidth(next.documentContentWidth);
        }
        if (typeof next.documentFontSize === "number" && !isFontSavePending()) {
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
        if (!initialPrefsRef.current && typeof next.documentContentWidth === "number") {
          onSyncContentWidth(next.documentContentWidth);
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
  }, [isFontSavePending, onSyncContentWidth]);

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
    void documentBridge.setWindowTitle(`${prefix}${snapshot.fileName} — DayNote`).catch(() => {});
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
      setActionError(err instanceof Error ? err.message : String(err));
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

  return {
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
  };
}
