import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SettingsSnapshot } from "../../types/settings";
import type { UpdateStatusPayload } from "../../types/updater";

export const UPDATER_STATE_EVENT = "daynote://updater-state";

const MOCK_CURRENT_VERSION = "0.2.3";
const MOCK_NEXT_VERSION = "0.2.5";
const MOCK_RELEASE_NOTES =
  "- 新增每 6 小时后台静默巡检、休眠唤醒与断网恢复提醒\n" +
  "- 支持后台自动下载更新，就绪后一键重启安装\n" +
  "- 支持跳过指定版本与下载失败直接重试";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

export function resolveMockUpdaterStatus(
  param: string | null | undefined,
  nowIso: string = new Date().toISOString()
): UpdateStatusPayload {
  const normalized = (param ?? "").trim().toLowerCase();
  switch (normalized) {
    case "downloading":
      return {
        status: "downloading",
        currentVersion: MOCK_CURRENT_VERSION,
        version: MOCK_NEXT_VERSION,
        downloaded: 6_400_000,
        total: 12_800_000,
        lastCheckedAt: nowIso,
      };
    case "ready":
    case "ready_to_install":
    case "readytoinstall":
      return {
        status: "readyToInstall",
        currentVersion: MOCK_CURRENT_VERSION,
        version: MOCK_NEXT_VERSION,
        date: "2026-12-28T06:00:00Z",
        body: MOCK_RELEASE_NOTES,
        lastCheckedAt: nowIso,
      };
    case "error_retry":
    case "error-retry":
      return {
        status: "error",
        currentVersion: MOCK_CURRENT_VERSION,
        message: "无法连接更新服务器，请检查网络或代理设置后重试",
        canRetryDownload: true,
        lastCheckedAt: nowIso,
      };
    case "error":
      return {
        status: "error",
        currentVersion: MOCK_CURRENT_VERSION,
        message: "检查更新超时，请检查网络连接后重试",
        canRetryDownload: false,
        lastCheckedAt: nowIso,
      };
    case "up_to_date":
    case "up-to-date":
    case "uptodate":
      return {
        status: "upToDate",
        currentVersion: MOCK_CURRENT_VERSION,
        lastCheckedAt: nowIso,
      };
    case "store_managed":
    case "store-managed":
    case "storemanaged":
      return {
        status: "storeManaged",
        currentVersion: MOCK_CURRENT_VERSION,
        lastCheckedAt: null,
      };
    case "checking":
      return {
        status: "checking",
        currentVersion: MOCK_CURRENT_VERSION,
        lastCheckedAt: null,
      };
    case "installing":
      return {
        status: "installing",
        currentVersion: MOCK_CURRENT_VERSION,
        version: MOCK_NEXT_VERSION,
        lastCheckedAt: nowIso,
      };
    case "idle":
      return {
        status: "idle",
        currentVersion: MOCK_CURRENT_VERSION,
        lastCheckedAt: null,
      };
    case "available":
    default:
      return {
        status: "available",
        currentVersion: MOCK_CURRENT_VERSION,
        version: MOCK_NEXT_VERSION,
        date: "2026-12-28T06:00:00Z",
        body: MOCK_RELEASE_NOTES,
        lastCheckedAt: nowIso,
      };
  }
}

function readMockUpdaterQueryParam(): string | null {
  if (typeof window === "undefined") return null;
  try {
    return new URLSearchParams(window.location.search).get("mockUpdater");
  } catch {
    return null;
  }
}

let mockStatus: UpdateStatusPayload | null = null;
const mockStatusListeners = new Set<(payload: UpdateStatusPayload) => void>();

let mockSkipVersionHandler:
  | ((version: string | null) => Promise<SettingsSnapshot>)
  | null = null;

export function registerMockSkipUpdateVersionHandler(
  handler: (version: string | null) => Promise<SettingsSnapshot>
): void {
  mockSkipVersionHandler = handler;
}

function ensureMockStatus(): UpdateStatusPayload {
  if (!mockStatus) {
    mockStatus = resolveMockUpdaterStatus(readMockUpdaterQueryParam());
  }
  return mockStatus;
}

function setMockStatus(next: UpdateStatusPayload): UpdateStatusPayload {
  mockStatus = next;
  for (const listener of mockStatusListeners) {
    listener(next);
  }
  return next;
}

export function resetMockUpdaterStateForTests(): void {
  mockStatus = null;
  mockStatusListeners.clear();
}

export const updaterBridge = {
  async getStatus(): Promise<UpdateStatusPayload> {
    if (isTauriRuntime()) {
      return invoke<UpdateStatusPayload>("get_update_status");
    }
    return ensureMockStatus();
  },

  async checkForUpdates(): Promise<UpdateStatusPayload> {
    if (isTauriRuntime()) {
      return invoke<UpdateStatusPayload>("check_for_updates");
    }
    const current = ensureMockStatus();
    setMockStatus({
      status: "checking",
      currentVersion: current.currentVersion,
      lastCheckedAt: current.lastCheckedAt ?? null,
    });
    await delay(300);
    const param = readMockUpdaterQueryParam();
    const normalized = (param ?? "").trim().toLowerCase();
    const next =
      normalized === "up_to_date" ||
      normalized === "up-to-date" ||
      normalized === "uptodate"
        ? resolveMockUpdaterStatus("up_to_date")
        : resolveMockUpdaterStatus("available");
    return setMockStatus(next);
  },

  async downloadUpdate(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("download_available_update");
      return;
    }
    const current = ensureMockStatus();
    const total = 12_800_000;
    const version =
      current.status === "available" ||
      current.status === "downloading" ||
      current.status === "readyToInstall" ||
      current.status === "installing"
        ? current.version
        : MOCK_NEXT_VERSION;
    const lastCheckedAt = current.lastCheckedAt ?? new Date().toISOString();

    setMockStatus({
      status: "downloading",
      currentVersion: current.currentVersion,
      version,
      downloaded: 3_200_000,
      total,
      lastCheckedAt,
    });
    await delay(180);
    setMockStatus({
      status: "downloading",
      currentVersion: current.currentVersion,
      version,
      downloaded: 9_600_000,
      total,
      lastCheckedAt,
    });
    await delay(180);
    setMockStatus({
      status: "readyToInstall",
      currentVersion: current.currentVersion,
      version,
      date: "2026-12-28T06:00:00Z",
      body: MOCK_RELEASE_NOTES,
      lastCheckedAt,
    });
  },

  async installReadyUpdate(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("install_ready_update");
      return;
    }
    const current = ensureMockStatus();
    const version =
      current.status === "readyToInstall" || current.status === "available"
        ? current.version
        : MOCK_NEXT_VERSION;
    setMockStatus({
      status: "installing",
      currentVersion: current.currentVersion,
      version,
      lastCheckedAt: current.lastCheckedAt ?? new Date().toISOString(),
    });
    await delay(300);
  },

  async installUpdate(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("install_available_update");
      return;
    }
    const current = ensureMockStatus();
    if (current.status !== "readyToInstall") {
      await this.downloadUpdate();
    }
    await this.installReadyUpdate();
  },

  async skipUpdateVersion(version: string | null): Promise<SettingsSnapshot> {
    if (isTauriRuntime()) {
      return invoke<SettingsSnapshot>("skip_update_version", { version });
    }
    if (mockSkipVersionHandler) {
      return mockSkipVersionHandler(version);
    }
    throw new Error("Mock settings handler is not registered");
  },

  async subscribeStatus(
    onStatus: (payload: UpdateStatusPayload) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      const unlisten = await listen<UpdateStatusPayload>(
        UPDATER_STATE_EVENT,
        (event) => onStatus(event.payload)
      );
      return unlisten;
    }
    mockStatusListeners.add(onStatus);
    return () => {
      mockStatusListeners.delete(onStatus);
    };
  },

  async openWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_updater_window");
    }
  },

  async closeWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("close_updater_window");
    }
  },

  async openStorePage(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_store_page");
      return;
    }
    window.open(
      "https://apps.microsoft.com/detail/9P3XSNWM5Q2J",
      "_blank",
      "noopener,noreferrer"
    );
  },

  async openStoreReview(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke<void>("open_store_review");
      return;
    }
    window.open(
      "https://apps.microsoft.com/detail/9P3XSNWM5Q2J",
      "_blank",
      "noopener,noreferrer"
    );
  },
};
