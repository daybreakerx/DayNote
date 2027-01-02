import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DockHideMode, NoteColor } from "../../types/note";
import {
  type AppLanguage,
  clampDocumentContentWidth,
  clampDocumentFontSize,
  clampNoteFontSize,
  type DirectorySwitchMode,
  type FeedbackContextPayload,
  MAX_DOCK_HANDLE_LENGTH,
  MAX_DOCK_PEEK_WIDTH,
  MAX_DOCK_STRIP_WIDTH,
  type MarkdownFileAssocStatus,
  MIN_DOCK_HANDLE_LENGTH,
  MIN_DOCK_PEEK_WIDTH,
  MIN_DOCK_STRIP_WIDTH,
  type NewNoteMode,
  type SetDefaultMarkdownResult,
  type SettingsSnapshot,
  type ShortcutAction,
  type ShortcutCheckResult,
  type ShortcutConfig,
  type SubmitFeedbackInput,
  type SubmitFeedbackResponse,
  type TrashAssetsResult,
  type UnreadableFile,
  type UnreferencedAssetsScan,
} from "../../types/settings";
import {
  DEFAULT_MOCK_DIR,
  loadMockNotes,
  loadMockSettings,
  mockImageStore,
  saveMockSettings,
  toSettingsSnapshot,
} from "./mockStorage";
import { deleteImageDataUrlCache, isTauriRuntime, SETTINGS_CHANGED_EVENT } from "./runtime";
import { registerMockSkipUpdateVersionHandler } from "./updaterBridge";

export const settingsBridge = {
  async getSettings(): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("get_settings");
    }
    return toSettingsSnapshot(loadMockSettings());
  },

  async pickNotesDirectory(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("pick_notes_directory");
    }
    const current = loadMockSettings().notesDir;
    return window.prompt("模拟选择数据目录（浏览器预览模式）", current);
  },

  async changeNotesDirectory(
    targetDir: string,
    mode: DirectorySwitchMode
  ): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("change_notes_directory", {
        targetDir,
        mode,
      });
    }
    const next = { ...loadMockSettings(), notesDir: targetDir.trim() || DEFAULT_MOCK_DIR };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async resetNotesDirectory(mode: DirectorySwitchMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("reset_notes_directory", { mode });
    }
    const next = { ...loadMockSettings(), notesDir: DEFAULT_MOCK_DIR };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async openNotesDirectory(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_notes_directory");
    }
  },

  async getUnreadableFiles(): Promise<UnreadableFile[]> {
    if (isTauriRuntime()) {
      return invoke<UnreadableFile[]>("get_unreadable_files");
    }
    return [];
  },

  async setAutostartEnabled(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_autostart_enabled", { enabled });
    }
    const next = { ...loadMockSettings(), autostartEnabled: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async openSystemStartupSettings(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_system_startup_settings");
    }
  },

  async getMarkdownFileAssocStatus(): Promise<MarkdownFileAssocStatus> {
    if (isTauriRuntime()) {
      return invoke<MarkdownFileAssocStatus>("get_markdown_file_assoc_status");
    }
    return {
      supported: true,
      isDefault: false,
      currentHandler: "Visual Studio Code",
      canSetDirectly: false,
      deepLinkSupported: true,
    };
  },

  async setDefaultMarkdownHandler(): Promise<SetDefaultMarkdownResult> {
    if (isTauriRuntime()) {
      return invoke<SetDefaultMarkdownResult>("set_default_markdown_handler");
    }
    return {
      status: {
        supported: true,
        isDefault: true,
        currentHandler: "DayNote",
        canSetDirectly: false,
        deepLinkSupported: true,
      },
      openedSystemSettings: false,
    };
  },

  async openSystemDefaultAppsSettings(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_system_default_apps_settings");
    }
  },

  async scanUnreferencedAssets(): Promise<UnreferencedAssetsScan> {
    if (isTauriRuntime()) {
      return invoke<UnreferencedAssetsScan>("scan_unreferenced_assets");
    }
    return {
      items: [],
      totalBytes: 0,
      scannedMarkdownCount: loadMockNotes().length,
      skippedRecentCount: 0,
    };
  },

  async trashUnreferencedAssets(relPaths: string[]): Promise<TrashAssetsResult> {
    if (isTauriRuntime()) {
      return invoke<TrashAssetsResult>("trash_unreferenced_assets", { relPaths });
    }
    for (const rel of relPaths) {
      mockImageStore.delete(rel);
      deleteImageDataUrlCache(rel);
    }
    return {
      deletedCount: relPaths.length,
      freedBytes: 0,
      failed: [],
    };
  },

  async revealAssetInFolder(relPath: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("reveal_asset_in_folder", { relPath });
    }
  },

  async checkShortcutAvailability(
    action: ShortcutAction,
    shortcut: string
  ): Promise<ShortcutCheckResult> {
    if (isTauriRuntime()) {
      return invoke<ShortcutCheckResult>("check_shortcut_availability", {
        action,
        shortcut,
      });
    }
    const current = loadMockSettings().shortcuts;
    const normalized = shortcut.trim().toLowerCase();
    const entries: Array<[ShortcutAction, string | null]> = [
      ["newNote", current.newNote],
      ["showAll", current.showAll],
      ["hideAll", current.hideAll],
      ["cheatSheet", current.cheatSheet],
    ];
    for (const [key, val] of entries) {
      if (key !== action && val && val.trim().toLowerCase() === normalized) {
        return {
          available: false,
          conflictReason: "与另一个 DayNote 快捷键重复",
        };
      }
    }
    return { available: true, conflictReason: null };
  },

  async updateShortcuts(shortcuts: ShortcutConfig): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_shortcuts", { shortcuts });
    }
    const next = { ...loadMockSettings(), shortcuts };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockHideMode(mode: DockHideMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_hide_mode", { mode });
    }
    const next = { ...loadMockSettings(), dockHideMode: mode };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockStripWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(
      MAX_DOCK_STRIP_WIDTH,
      Math.max(MIN_DOCK_STRIP_WIDTH, Math.round(width))
    );
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_strip_width", { width: clamped });
    }
    const next = { ...loadMockSettings(), dockStripWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockPeekWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(MAX_DOCK_PEEK_WIDTH, Math.max(MIN_DOCK_PEEK_WIDTH, Math.round(width)));
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_peek_width", { width: clamped });
    }
    const next = { ...loadMockSettings(), dockPeekWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDockHandleLength(length: number): Promise<SettingsSnapshot> {
    const clamped = Math.min(
      MAX_DOCK_HANDLE_LENGTH,
      Math.max(MIN_DOCK_HANDLE_LENGTH, Math.round(length))
    );
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_dock_handle_length", { length: clamped });
    }
    const next = { ...loadMockSettings(), dockHandleLength: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDefaultNoteColor(color: NoteColor): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_default_note_color", { color });
    }
    const next = { ...loadMockSettings(), defaultNoteColor: color };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateNewNoteMode(mode: NewNoteMode): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_new_note_mode", { mode });
    }
    const next = { ...loadMockSettings(), newNoteMode: mode };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDocumentContentWidth(width: number): Promise<SettingsSnapshot> {
    const clamped = clampDocumentContentWidth(width);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_document_content_width", {
        width: clamped,
      });
    }
    const next = { ...loadMockSettings(), documentContentWidth: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateNoteFontSize(size: number): Promise<SettingsSnapshot> {
    const clamped = clampNoteFontSize(size);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_note_font_size", { size: clamped });
    }
    const next = { ...loadMockSettings(), noteFontSize: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async updateDocumentFontSize(size: number): Promise<SettingsSnapshot> {
    const clamped = clampDocumentFontSize(size);
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("update_document_font_size", {
        size: clamped,
      });
    }
    const next = { ...loadMockSettings(), documentFontSize: clamped };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAppLanguage(language: AppLanguage): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_app_language", { language });
    }
    const next = { ...loadMockSettings(), language };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAutoCheckUpdates(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_auto_check_updates", { enabled });
    }
    const next = { ...loadMockSettings(), autoCheckUpdates: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setAutoDownloadUpdates(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_auto_download_updates", { enabled });
    }
    const next = { ...loadMockSettings(), autoDownloadUpdates: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setReceiveBetaUpdates(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_receive_beta_updates", { enabled });
    }
    const next = { ...loadMockSettings(), receiveBetaUpdates: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async getFeedbackContext(): Promise<FeedbackContextPayload> {
    if (isTauriRuntime()) {
      return invoke<FeedbackContextPayload>("get_feedback_context");
    }
    const current = loadMockSettings();
    return {
      appVersion: "0.2.6",
      platform: "windows",
      osVersion: "windows_11_26100",
      installChannel: "nsis",
      locale: current.language === "en" ? "en" : "zh-CN",
      receiveBetaUpdates: current.receiveBetaUpdates,
      hasCrashLog: false,
      crashLogExcerpt: null,
      defaultContact: null,
    };
  },

  async submitFeedback(input: SubmitFeedbackInput): Promise<SubmitFeedbackResponse> {
    if (isTauriRuntime()) {
      return invoke<SubmitFeedbackResponse>("submit_feedback", { input });
    }
    return {
      id: "mock-feedback-id",
      createdAt: new Date().toISOString(),
    };
  },

  async skipUpdateVersion(version: string | null): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("skip_update_version", { version });
    }
    const trimmed = version?.trim() || null;
    const next = { ...loadMockSettings(), skippedUpdateVersion: trimmed };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async dismissWelcomeCloudGuide(): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("dismiss_welcome_cloud_guide");
    }
    const next = { ...loadMockSettings(), welcomeCloudGuideDismissed: true };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async setTelemetryEnabled(enabled: boolean): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("set_telemetry_enabled", { enabled });
    }
    const next = { ...loadMockSettings(), telemetryEnabled: enabled };
    saveMockSettings(next);
    return toSettingsSnapshot(next);
  },

  async subscribeSettingsChanged(
    onChanged: (snapshot: SettingsSnapshot) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) return () => {};
    return listen<SettingsSnapshot>(SETTINGS_CHANGED_EVENT, (event) => onChanged(event.payload));
  },

  async openWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_settings_window");
    }
  },

  async closeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_settings_window");
    }
  },
};

registerMockSkipUpdateVersionHandler((version) => settingsBridge.skipUpdateVersion(version));
