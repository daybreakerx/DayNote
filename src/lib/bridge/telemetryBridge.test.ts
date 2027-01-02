import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import {
  resetTelemetryStateForTests,
  telemetryBridge,
} from "./telemetryBridge";

describe("telemetryBridge", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    resetTelemetryStateForTests();
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("is a silent no-op outside Tauri runtime", async () => {
    vi.stubGlobal("window", {});
    await telemetryBridge.recordDocumentModeToggled("read");
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("deduplicates cloud_onboarding_shown per session per entry", async () => {
    await telemetryBridge.recordCloudOnboardingShown("first_run_settings");
    await telemetryBridge.recordCloudOnboardingShown("first_run_settings");
    await telemetryBridge.recordCloudOnboardingShown("account_tab");
    await telemetryBridge.recordCloudOnboardingShown("note_welcome_card");
    await telemetryBridge.recordCloudOnboardingShown("note_welcome_card");

    expect(invokeMock).toHaveBeenCalledTimes(3);
    expect(invokeMock).toHaveBeenNthCalledWith(1, "record_telemetry_event", {
      event: {
        name: "cloud_onboarding_shown",
        props: { entry: "first_run_settings" },
      },
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, "record_telemetry_event", {
      event: {
        name: "cloud_onboarding_shown",
        props: { entry: "account_tab" },
      },
    });
    expect(invokeMock).toHaveBeenNthCalledWith(3, "record_telemetry_event", {
      event: {
        name: "cloud_onboarding_shown",
        props: { entry: "note_welcome_card" },
      },
    });
  });

  it("deduplicates frontend errors by local fingerprint, caps per bucket, and never transmits fingerprint", async () => {
    await telemetryBridge.recordFrontendError(
      "frontend_render_error",
      "secret/path/C:\\Users\\Alice\\note.md:boom"
    );
    await telemetryBridge.recordFrontendError(
      "frontend_render_error",
      "secret/path/C:\\Users\\Alice\\note.md:boom"
    );
    expect(invokeMock).toHaveBeenCalledTimes(1);
    const [, firstPayload] = invokeMock.mock.calls[0];
    expect(firstPayload).toEqual({
      event: {
        name: "error_occurred",
        props: {
          domain: "frontend",
          errorCode: "frontend_render_error",
        },
      },
    });
    expect(JSON.stringify(firstPayload)).not.toContain("Alice");

    // Cap at 10 distinct fingerprints per bucket per session
    for (let i = 0; i < 15; i += 1) {
      await telemetryBridge.recordFrontendError(
        "frontend_render_error",
        `distinct-error-${i}`
      );
    }
    expect(invokeMock).toHaveBeenCalledTimes(10);
  });
});
