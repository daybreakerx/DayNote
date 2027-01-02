import { invoke } from "@tauri-apps/api/core";
import type { RecoverySnapshot } from "../../types/recovery";
import { DEFAULT_MOCK_DIR } from "./mockStorage";
import { isTauriRuntime, type NativeTooltipPayload } from "./runtime";

export const windowBridge = {
  async revealUtilityWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("reveal_utility_window");
    } catch {
      // Rust fallback timer guarantees visibility if IPC fails
    }
  },
};

export const tooltipBridge = {
  async showNativeTooltip(request: NativeTooltipPayload): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    try {
      return await invoke<boolean>("show_native_tooltip", { request });
    } catch {
      return false;
    }
  },

  async hideNativeTooltip(tooltipId?: string): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("hide_native_tooltip", {
        tooltipId: tooltipId ?? null,
      });
    } catch {
      // Ignore best-effort hide errors
    }
  },
};

export const recoveryBridge = {
  async reportFrontendError(source: string, message: string, stack?: string | null): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("report_frontend_error", {
        source,
        message,
        stack: stack ?? null,
      });
    } catch {
      // Never throw while reporting errors
    }
  },

  async getState(): Promise<RecoverySnapshot> {
    if (isTauriRuntime()) {
      return invoke<RecoverySnapshot>("get_recovery_state");
    }
    return {
      active: true,
      reason: "crashLoop",
      consecutiveCrashes: 2,
      currentVersion: "0.2.2",
      crashLogPath: "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote\\logs\\crash.log",
      lastCrashExcerpt:
        "=== DayNote Panic | 2026-12-27T12:00:00Z | v0.2.2 | thread=main ===\nPayload: preview simulated panic\nLocation: src/lib.rs:42:5",
      notesDir: DEFAULT_MOCK_DIR,
      configDir: "C:\\Users\\Preview\\AppData\\Roaming\\com.daybreaker.daynote",
      isMsix: false,
    };
  },

  async openNotesDir(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_open_notes_dir");
    }
  },

  async openLogsDir(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_open_logs_dir");
    }
  },

  async resetLayout(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("recovery_reset_layout");
    }
    return `meta.json.backup-${Math.floor(Date.now() / 1000)}`;
  },

  async resetSettings(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>("recovery_reset_settings");
    }
    return `settings.json.backup-${Math.floor(Date.now() / 1000)}`;
  },

  async relaunchNormal(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_relaunch_normal");
    }
  },

  async quitApp(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("recovery_quit_app");
    }
  },
};
