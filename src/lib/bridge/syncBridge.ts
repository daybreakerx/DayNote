import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  CloudRegion,
  McpOverviewResponse,
  SyncSnapshot,
} from "../../types/sync";

export const SYNC_CHANGED_EVENT = "daynote://sync-changed";
export const SETTINGS_SELECT_SECTION_EVENT = "daynote://settings-select-section";
const APP_FLUSH_BEFORE_EXIT_EVENT = "daynote://flush-before-exit";

const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_ORIGIN: Record<CloudRegion, string> = {
  cn: "https://note.daybreaker.cn",
  global: "https://note-global.daybreaker.cn",
};

let mockSyncState: SyncSnapshot = {
  status: "logged_out",
  region: "cn",
  cloudOrigin: MOCK_ORIGIN.cn,
  loggedIn: false,
  syncEnabled: true,
  accountId: null,
  email: null,
  displayName: null,
  avatarUrl: null,
  createdAt: null,
  deletionScheduledAt: null,
  deletionPending: false,
  authExpiredAt: null,
  dismissedAlertKey: null,
  subscription: null,
  quota: null,
  mcpEnabled: false,
  lastSyncedAt: null,
  lastError: null,
  preflight: {
    hasWarnings: false,
    hasObsidianDir: false,
    hasGitDir: false,
    extraSubdirCount: 0,
    topLevelMdCount: 3,
    warnings: [],
  },
  preflightDismissed: false,
  conflicts: [],
  warnings: [],
  featureFlags: {},
};

const mockSyncListeners = new Set<(snapshot: SyncSnapshot) => void>();
const mockSectionListeners = new Set<(section: string) => void>();

function emitMockSync(): void {
  const copy = { ...mockSyncState };
  for (const listener of mockSyncListeners) {
    listener(copy);
  }
}

export const syncBridge = {
  async getSnapshot(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("get_sync_snapshot");
    }
    return { ...mockSyncState };
  },

  async setRegion(region: CloudRegion): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("set_cloud_region", { region });
    }
    mockSyncState = {
      ...mockSyncState,
      region,
      cloudOrigin: MOCK_ORIGIN[region],
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async startLogin(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("start_cloud_login");
    }
    mockSyncState = {
      ...mockSyncState,
      status: "synced",
      loggedIn: true,
      accountId: "mock-account-1",
      email: "daybreaker@example.com",
      displayName: "Daybreaker",
      avatarUrl: null,
      createdAt: "2026-01-01T00:00:00Z",
      deletionScheduledAt: null,
      deletionPending: false,
      authExpiredAt: null,
      dismissedAlertKey: null,
      syncEnabled: true,
      mcpEnabled: true,
      subscription: {
        status: "active",
        planCode: "pro_yearly",
        provider: "alipay",
        storageQuotaBytes: 1024 * 1024 * 1024,
        noteQuotaCount: 2000,
        currentPeriodEnd: "2027-12-22T00:00:00Z",
        writable: true,
      },
      quota: {
        storageUsedBytes: 12 * 1024 * 1024,
        storageQuotaBytes: 1024 * 1024 * 1024,
        noteCount: 3,
        noteQuotaCount: 2000,
      },
      lastSyncedAt: new Date().toISOString(),
      lastError: null,
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async cancelLogin(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("cancel_cloud_login");
    }
    mockSyncState = {
      ...mockSyncState,
      status: mockSyncState.loggedIn ? "idle" : "logged_out",
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async logout(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("logout_cloud");
    }
    mockSyncState = {
      ...mockSyncState,
      status: "logged_out",
      loggedIn: false,
      accountId: null,
      email: null,
      displayName: null,
      avatarUrl: null,
      createdAt: null,
      deletionScheduledAt: null,
      deletionPending: false,
      authExpiredAt: null,
      dismissedAlertKey: null,
      subscription: null,
      quota: null,
      mcpEnabled: false,
      lastSyncedAt: null,
      lastError: null,
      conflicts: [],
      warnings: [],
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async setSyncEnabled(enabled: boolean): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("set_cloud_sync_enabled", { enabled });
    }
    mockSyncState = {
      ...mockSyncState,
      syncEnabled: enabled,
      status: mockSyncState.loggedIn
        ? enabled
          ? "synced"
          : "paused"
        : "logged_out",
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async syncNow(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("sync_cloud_now");
    }
    mockSyncState = {
      ...mockSyncState,
      status: "synced",
      lastSyncedAt: new Date().toISOString(),
      lastError: null,
    };
    emitMockSync();
    return { ...mockSyncState };
  },

  async flushSyncNow(): Promise<void> {
    if (isTauri()) {
      await invoke("flush_cloud_sync_now");
    }
  },

  async setNoteEditingDirty(noteId: string, dirty: boolean): Promise<void> {
    if (isTauri()) {
      await invoke("set_note_editing_dirty", { noteId, dirty });
    }
  },

  async dismissPreflight(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("dismiss_sync_preflight");
    }
    mockSyncState = { ...mockSyncState, preflightDismissed: true };
    emitMockSync();
    return { ...mockSyncState };
  },

  async dismissConflicts(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("dismiss_sync_conflicts");
    }
    mockSyncState = { ...mockSyncState, conflicts: [] };
    emitMockSync();
    return { ...mockSyncState };
  },

  async dismissWarnings(): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("dismiss_sync_warnings");
    }
    mockSyncState = { ...mockSyncState, warnings: [] };
    emitMockSync();
    return { ...mockSyncState };
  },

  async dismissSyncAlert(alertKey: string): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("dismiss_sync_alert", { alertKey });
    }
    mockSyncState = { ...mockSyncState, dismissedAlertKey: alertKey };
    emitMockSync();
    return { ...mockSyncState };
  },

  async getMcpOverview(): Promise<McpOverviewResponse> {
    if (isTauri()) {
      return invoke<McpOverviewResponse>("get_mcp_overview");
    }
    const origin = mockSyncState.cloudOrigin;
    return {
      mcpEnabled: mockSyncState.mcpEnabled,
      endpoints: {
        standard: `${origin}/mcp`,
        gemini: `${origin}/mcp/gemini`,
      },
    };
  },

  async setMcpEnabled(enabled: boolean): Promise<SyncSnapshot> {
    if (isTauri()) {
      return invoke<SyncSnapshot>("set_mcp_enabled", { enabled });
    }
    mockSyncState = { ...mockSyncState, mcpEnabled: enabled };
    emitMockSync();
    return { ...mockSyncState };
  },

  async openSettingsSection(section: string): Promise<void> {
    if (isTauri()) {
      await invoke("open_settings_section", { section });
      return;
    }
    for (const listener of mockSectionListeners) {
      listener(section);
    }
  },

  subscribeSyncChanged(
    callback: (snapshot: SyncSnapshot) => void
  ): Promise<() => void> {
    if (isTauri()) {
      return listen<SyncSnapshot>(SYNC_CHANGED_EVENT, (event) => {
        if (event.payload) callback(event.payload);
      });
    }
    mockSyncListeners.add(callback);
    return Promise.resolve(() => {
      mockSyncListeners.delete(callback);
    });
  },

  subscribeSettingsSection(
    callback: (section: string) => void
  ): Promise<() => void> {
    if (isTauri()) {
      return listen<string>(SETTINGS_SELECT_SECTION_EVENT, (event) => {
        if (typeof event.payload === "string") callback(event.payload);
      });
    }
    mockSectionListeners.add(callback);
    return Promise.resolve(() => {
      mockSectionListeners.delete(callback);
    });
  },

  subscribeFlushBeforeExit(callback: () => void): Promise<() => void> {
    if (isTauri()) {
      return listen(APP_FLUSH_BEFORE_EXIT_EVENT, () => {
        callback();
      });
    }
    return Promise.resolve(() => {});
  },
};
