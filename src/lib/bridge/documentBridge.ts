import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  DocumentExternalChangePayload,
  DocumentSaveImageResult,
  DocumentSaveResult,
  DocumentSnapshot,
} from "../../types/document";
import { isTauriRuntime } from "./runtime";

export const DOCUMENT_EXTERNAL_CHANGED_EVENT = "daynote://document-external-changed";
export const DOCUMENT_CLOSE_REQUESTED_EVENT = "daynote://document-close-requested";
export const DOCUMENT_FLUSH_AND_CLOSE_EVENT = "daynote://document-flush-and-close";

export interface DocumentPrefsBootstrap {
  contentWidth: number;
  fontSize: number;
}

declare global {
  interface Window {
    __DAYNOTE_DOC_BOOTSTRAP__?: DocumentSnapshot | null;
    __DAYNOTE_DOC_PREFS__?: DocumentPrefsBootstrap | null;
  }
}

let cachedDocBootstrap: DocumentSnapshot | null | undefined;
let cachedDocPrefsBootstrap: DocumentPrefsBootstrap | null | undefined;
const docImageCache = new Map<string, string>();

const MOCK_DOC_STORAGE_KEY = "daynote.mock.document";

const DEFAULT_MOCK_DOC: DocumentSnapshot = {
  windowLabel: "doc-preview",
  filePath: "D:\\Documents\\README.md",
  fileName: "README.md",
  parentDir: "D:\\Documents",
  readOnly: false,
  content:
    "# Standalone Markdown Mode\n\n" +
    "Open any `.md` or `.markdown` file directly without mixing it into sticky notes.\n\n" +
    "- [x] Instant Live Preview editing (`Ctrl+E` toggles Reading Mode)\n" +
    "- [ ] Manual save with `Ctrl+S` and external change detection\n" +
    "- [ ] Find & Replace with `Ctrl+F` / `Ctrl+H`\n",
};

function loadMockDoc(): DocumentSnapshot {
  if (typeof window === "undefined") return DEFAULT_MOCK_DOC;
  try {
    const raw = window.localStorage.getItem(MOCK_DOC_STORAGE_KEY);
    if (!raw) return DEFAULT_MOCK_DOC;
    return { ...DEFAULT_MOCK_DOC, ...(JSON.parse(raw) as Partial<DocumentSnapshot>) };
  } catch {
    return DEFAULT_MOCK_DOC;
  }
}

function saveMockDoc(next: DocumentSnapshot): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(MOCK_DOC_STORAGE_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors in preview mode
  }
}

export const documentBridge = {
  consumeBootstrap(expectedWindowLabel: string | null): DocumentSnapshot | null {
    if (typeof window === "undefined") return null;
    if (cachedDocBootstrap !== undefined) {
      if (
        cachedDocBootstrap &&
        expectedWindowLabel &&
        cachedDocBootstrap.windowLabel !== expectedWindowLabel
      ) {
        return null;
      }
      return cachedDocBootstrap;
    }

    const raw = window.__DAYNOTE_DOC_BOOTSTRAP__ ?? null;
    window.__DAYNOTE_DOC_BOOTSTRAP__ = null;
    cachedDocBootstrap = raw;
    if (!raw) return null;
    if (expectedWindowLabel && raw.windowLabel !== expectedWindowLabel) {
      return null;
    }
    return raw;
  },

  consumePrefsBootstrap(): DocumentPrefsBootstrap | null {
    if (typeof window === "undefined") return null;
    if (cachedDocPrefsBootstrap !== undefined) {
      return cachedDocPrefsBootstrap;
    }
    const raw = window.__DAYNOTE_DOC_PREFS__ ?? null;
    window.__DAYNOTE_DOC_PREFS__ = null;
    cachedDocPrefsBootstrap = raw;
    return raw;
  },

  async getState(windowLabel: string): Promise<DocumentSnapshot> {
    if (isTauriRuntime()) {
      return invoke<DocumentSnapshot>("get_document_state", { windowLabel });
    }
    return loadMockDoc();
  },

  async saveFile(windowLabel: string, content: string): Promise<DocumentSaveResult> {
    if (isTauriRuntime()) {
      return invoke<DocumentSaveResult>("save_document_file", {
        windowLabel,
        content,
      });
    }
    const current = loadMockDoc();
    saveMockDoc({ ...current, content });
    return { savedAt: new Date().toISOString(), contentHash: String(content.length) };
  },

  async reloadFile(windowLabel: string): Promise<DocumentSnapshot> {
    if (isTauriRuntime()) {
      return invoke<DocumentSnapshot>("reload_document_file", { windowLabel });
    }
    return loadMockDoc();
  },

  async readImage(windowLabel: string, rawSrc: string): Promise<string | null> {
    const trimmed = rawSrc.trim();
    if (!trimmed) return null;
    if (/^(https?:|data:image\/)/i.test(trimmed)) {
      return trimmed;
    }
    const cacheKey = `${windowLabel}::${trimmed}`;
    const cached = docImageCache.get(cacheKey);
    if (cached) return cached;

    if (isTauriRuntime()) {
      try {
        const dataUrl = await invoke<string>("read_document_image", {
          windowLabel,
          rawSrc: trimmed,
        });
        docImageCache.set(cacheKey, dataUrl);
        return dataUrl;
      } catch {
        return null;
      }
    }
    return null;
  },

  async savePastedImage(
    windowLabel: string,
    mimeType: string,
    bytes: Uint8Array
  ): Promise<DocumentSaveImageResult> {
    if (isTauriRuntime()) {
      return invoke<DocumentSaveImageResult>("save_document_pasted_image", {
        windowLabel,
        mimeType,
        bytes: Array.from(bytes),
      });
    }
    const ext =
      mimeType === "image/jpeg" || mimeType === "image/jpg"
        ? "jpg"
        : mimeType === "image/webp"
          ? "webp"
          : mimeType === "image/gif"
            ? "gif"
            : "png";
    const fileName = `image-${Date.now()}.${ext}`;
    let binary = "";
    for (let i = 0; i < bytes.length; i += 1) {
      binary += String.fromCharCode(bytes[i]);
    }
    const dataUrl = `data:${mimeType || "image/png"};base64,${btoa(binary)}`;
    docImageCache.set(`${windowLabel}::${fileName}`, dataUrl);
    return { relPath: fileName, fileName };
  },

  async openFile(path: string): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>("open_document_file", { path });
    }
    return "doc-preview";
  },

  async revealInFolder(windowLabel: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("reveal_document_in_folder", { windowLabel });
    }
  },

  async revealWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("reveal_document_window");
    }
  },

  async forceCloseWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("force_close_document_window");
    }
  },

  async setWindowTitle(title: string): Promise<void> {
    if (typeof document !== "undefined") {
      document.title = title;
    }
    if (isTauriRuntime()) {
      await getCurrentWindow().setTitle(title);
    }
  },

  async minimizeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await getCurrentWindow().minimize();
    }
  },

  async toggleMaximizeWindow(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    const win = getCurrentWindow();
    await win.toggleMaximize();
    return win.isMaximized();
  },

  async isMaximized(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    return getCurrentWindow().isMaximized();
  },

  async subscribeResized(onResized: (maximized: boolean) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    const win = getCurrentWindow();
    return win.onResized(() => {
      void win.isMaximized().then(onResized).catch(() => {});
    });
  },

  async subscribeExternalChanged(
    onChanged: (payload: DocumentExternalChangePayload) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<DocumentExternalChangePayload>(
      DOCUMENT_EXTERNAL_CHANGED_EVENT,
      (event) => onChanged(event.payload)
    );
  },

  async subscribeCloseRequested(onRequested: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<string>(DOCUMENT_CLOSE_REQUESTED_EVENT, () => onRequested());
  },

  async subscribeFlushAndClose(onFlushAndClose: () => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<string>(DOCUMENT_FLUSH_AND_CLOSE_EVENT, () => onFlushAndClose());
  },

  async subscribeFileDrop(onDropPaths: (paths: string[]) => void): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return getCurrentWindow().onDragDropEvent((event) => {
      if (event.payload.type === "drop" && event.payload.paths.length > 0) {
        onDropPaths(event.payload.paths);
      }
    });
  },
};
