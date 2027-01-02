import { beforeEach, describe, expect, it } from "vitest";
import {
  formatPrereleaseBadge,
  isPrereleaseVersion,
  isUpdateVersionSkipped,
  shouldShowAboutUpdateDot,
  type UpdateStatusPayload,
} from "../../types/updater";
import { settingsBridge, updaterBridge } from "./index";
import {
  resetMockUpdaterStateForTests,
  resolveMockUpdaterStatus,
} from "./updaterBridge";

describe("updaterBridge & updater state helpers", () => {
  beforeEach(() => {
    resetMockUpdaterStateForTests();
  });

  it("resolves every ?mockUpdater preview state accurately", () => {
    const fixedTime = "2026-12-28T06:00:00Z";

    const avail = resolveMockUpdaterStatus("available", fixedTime);
    expect(avail.status).toBe("available");
    if (avail.status === "available") {
      expect(avail.version).toBe("0.2.5");
      expect(avail.lastCheckedAt).toBe(fixedTime);
    }

    const dl = resolveMockUpdaterStatus("downloading", fixedTime);
    expect(dl.status).toBe("downloading");
    if (dl.status === "downloading") {
      expect(dl.downloaded).toBeGreaterThan(0);
      expect(dl.total).toBeGreaterThan(dl.downloaded);
    }

    const ready = resolveMockUpdaterStatus("ready", fixedTime);
    expect(ready.status).toBe("readyToInstall");
    if (ready.status === "readyToInstall") {
      expect(ready.version).toBe("0.2.5");
      expect(ready.body).toBeTruthy();
    }

    const errRetry = resolveMockUpdaterStatus("error_retry", fixedTime);
    expect(errRetry.status).toBe("error");
    if (errRetry.status === "error") {
      expect(errRetry.canRetryDownload).toBe(true);
    }

    const errNonRetry = resolveMockUpdaterStatus("error", fixedTime);
    expect(errNonRetry.status).toBe("error");
    if (errNonRetry.status === "error") {
      expect(errNonRetry.canRetryDownload).toBe(false);
    }

    const upToDate = resolveMockUpdaterStatus("up_to_date", fixedTime);
    expect(upToDate.status).toBe("upToDate");
    expect(upToDate.lastCheckedAt).toBe(fixedTime);

    expect(resolveMockUpdaterStatus("store_managed", fixedTime).status).toBe(
      "storeManaged"
    );
    expect(resolveMockUpdaterStatus("checking", fixedTime).status).toBe(
      "checking"
    );
    expect(resolveMockUpdaterStatus("installing", fixedTime).status).toBe(
      "installing"
    );
    expect(resolveMockUpdaterStatus(null, fixedTime).status).toBe("available");
  });

  it("computes About sidebar dot visibility with skipped version filtering", () => {
    const avail: UpdateStatusPayload = {
      status: "available",
      currentVersion: "0.2.3",
      version: "0.2.5",
      date: null,
      body: null,
    };
    const ready: UpdateStatusPayload = {
      status: "readyToInstall",
      currentVersion: "0.2.3",
      version: "0.2.5",
      date: null,
      body: null,
    };
    const downloading: UpdateStatusPayload = {
      status: "downloading",
      currentVersion: "0.2.3",
      version: "0.2.5",
      downloaded: 100,
      total: 1000,
    };

    expect(isUpdateVersionSkipped("0.2.5", "0.2.5")).toBe(true);
    expect(isUpdateVersionSkipped("0.2.6", "0.2.5")).toBe(false);
    expect(isUpdateVersionSkipped("0.2.5", null)).toBe(false);

    expect(shouldShowAboutUpdateDot(avail, null)).toBe(true);
    expect(shouldShowAboutUpdateDot(avail, "0.2.4")).toBe(true);
    expect(shouldShowAboutUpdateDot(avail, "0.2.5")).toBe(false);

    // ReadyToInstall always lights up the dot.
    expect(shouldShowAboutUpdateDot(ready, "0.2.5")).toBe(true);

    // Other states do not light up the dot.
    expect(shouldShowAboutUpdateDot(downloading, null)).toBe(false);
    expect(
      shouldShowAboutUpdateDot(
        { status: "upToDate", currentVersion: "0.2.3" },
        null
      )
    ).toBe(false);
    expect(shouldShowAboutUpdateDot(null, null)).toBe(false);
  });

  it("drives mock download -> readyToInstall -> installing transitions via subscribeStatus", async () => {
    const seen: string[] = [];
    const unlisten = await updaterBridge.subscribeStatus((payload) => {
      seen.push(payload.status);
    });

    const initial = await updaterBridge.getStatus();
    expect(initial.status).toBe("available");

    await updaterBridge.downloadUpdate();
    expect(seen).toContain("downloading");
    expect(seen[seen.length - 1]).toBe("readyToInstall");

    const ready = await updaterBridge.getStatus();
    expect(ready.status).toBe("readyToInstall");

    await updaterBridge.installReadyUpdate();
    expect(seen[seen.length - 1]).toBe("installing");

    unlisten();
  });

  it("exposes default auto-update settings and persists toggles & skipped version in mock mode", async () => {
    const initial = await settingsBridge.getSettings();
    expect(initial.autoCheckUpdates).toBe(true);
    expect(initial.autoDownloadUpdates).toBe(false);
    expect(initial.notifiedUpdateVersion).toBeNull();
    expect(initial.skippedUpdateVersion).toBeNull();

    const toggledCheck = await settingsBridge.setAutoCheckUpdates(false);
    expect(toggledCheck.autoCheckUpdates).toBe(false);

    const toggledDownload = await settingsBridge.setAutoDownloadUpdates(true);
    expect(toggledDownload.autoDownloadUpdates).toBe(true);

    const skipped = await updaterBridge.skipUpdateVersion("0.2.5");
    expect(skipped.skippedUpdateVersion).toBe("0.2.5");

    const cleared = await settingsBridge.skipUpdateVersion(null);
    expect(cleared.skippedUpdateVersion).toBeNull();

    expect(initial.receiveBetaUpdates).toBe(false);
    const toggledBeta = await settingsBridge.setReceiveBetaUpdates(true);
    expect(toggledBeta.receiveBetaUpdates).toBe(true);
  });

  it("identifies prerelease versions and formats RC vs Beta badges", () => {
    expect(isPrereleaseVersion("0.2.7")).toBe(false);
    expect(isPrereleaseVersion("0.2.7-rc.1")).toBe(true);
    expect(isPrereleaseVersion("0.2.7-beta.2")).toBe(true);
    expect(isPrereleaseVersion(null)).toBe(false);

    expect(formatPrereleaseBadge("0.2.7")).toBeNull();
    expect(formatPrereleaseBadge("0.2.7-rc.1")).toBe("RC");
    expect(formatPrereleaseBadge("0.2.7-RC2")).toBe("RC");
    expect(formatPrereleaseBadge("0.2.7-beta.1")).toBe("Beta");
    expect(formatPrereleaseBadge("0.2.7-alpha.1")).toBe("Beta");
  });
});
