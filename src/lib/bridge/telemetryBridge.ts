import { invoke } from "@tauri-apps/api/core";

export type OnboardingEntry =
  | "first_run_settings"
  | "note_welcome_card"
  | "account_tab";

export type DocumentTelemetryMode = "edit" | "read";

export type FrontendTelemetryErrorCode =
  | "frontend_render_error"
  | "frontend_ipc_error"
  | "frontend_unhandled_rejection"
  | "unknown";

export type FrontendTelemetryEventPayload =
  | {
      name: "cloud_onboarding_shown";
      props: { entry: OnboardingEntry };
    }
  | {
      name: "document_mode_toggled";
      props: { mode: DocumentTelemetryMode };
    }
  | {
      name: "error_occurred";
      props: {
        domain: "frontend";
        errorCode: FrontendTelemetryErrorCode;
      };
    };

const MAX_ERROR_FINGERPRINTS = 500;
const MAX_ERRORS_PER_BUCKET_PER_SESSION = 10;

const seenOnboardingEntries = new Set<OnboardingEntry>();
const seenErrorFingerprints = new Set<string>();
const errorBucketCounts = new Map<FrontendTelemetryErrorCode, number>();

const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function resetTelemetryStateForTests(): void {
  seenOnboardingEntries.clear();
  seenErrorFingerprints.clear();
  errorBucketCounts.clear();
}

export const telemetryBridge = {
  async recordEvent(event: FrontendTelemetryEventPayload): Promise<void> {
    if (!isTauriRuntime()) return;
    try {
      await invoke<void>("record_telemetry_event", { event });
    } catch {
      // Telemetry is strictly best-effort and must never surface UI errors.
    }
  },

  async recordCloudOnboardingShown(entry: OnboardingEntry): Promise<void> {
    if (seenOnboardingEntries.has(entry)) return;
    seenOnboardingEntries.add(entry);
    await this.recordEvent({
      name: "cloud_onboarding_shown",
      props: { entry },
    });
  },

  async recordDocumentModeToggled(mode: DocumentTelemetryMode): Promise<void> {
    await this.recordEvent({
      name: "document_mode_toggled",
      props: { mode },
    });
  },

  /**
   * Deduplicates frontend errors locally in memory by `fingerprint` and caps emissions
   * per session per bucket. `fingerprint` is NEVER transmitted over IPC or network.
   */
  async recordFrontendError(
    errorCode: FrontendTelemetryErrorCode,
    fingerprint: string
  ): Promise<void> {
    const normalized = `${errorCode}:${fingerprint.trim().slice(0, 160)}`;
    if (seenErrorFingerprints.has(normalized)) return;
    const currentCount = errorBucketCounts.get(errorCode) ?? 0;
    if (currentCount >= MAX_ERRORS_PER_BUCKET_PER_SESSION) return;

    if (seenErrorFingerprints.size >= MAX_ERROR_FINGERPRINTS) {
      const oldest = seenErrorFingerprints.values().next().value;
      if (oldest !== undefined) {
        seenErrorFingerprints.delete(oldest);
      }
    }
    seenErrorFingerprints.add(normalized);
    errorBucketCounts.set(errorCode, currentCount + 1);

    await this.recordEvent({
      name: "error_occurred",
      props: {
        domain: "frontend",
        errorCode,
      },
    });
  },
};
