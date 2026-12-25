import { describe, expect, it } from "vitest";
import {
  resolveAutoSyncBadge,
  shouldStackAccountMeta,
} from "./AccountSettingsPanel";

describe("shouldStackAccountMeta", () => {
  it("keeps email and expiry on one line when total width fits container", () => {
    expect(shouldStackAccountMeta(140, 10, 110, 300)).toBe(false);
    expect(shouldStackAccountMeta(140, 10, 110, 260)).toBe(false);
  });

  it("stacks email and expiry onto two lines when total width exceeds container", () => {
    expect(shouldStackAccountMeta(140, 10, 110, 259)).toBe(true);
    expect(shouldStackAccountMeta(180, 10, 120, 220)).toBe(true);
  });

  it("does not stack when only one segment has width or container is not measured yet", () => {
    expect(shouldStackAccountMeta(0, 0, 110, 200)).toBe(false);
    expect(shouldStackAccountMeta(140, 0, 0, 200)).toBe(false);
    expect(shouldStackAccountMeta(0, 0, 250, 200)).toBe(false);
    expect(shouldStackAccountMeta(250, 0, 0, 200)).toBe(false);
    expect(shouldStackAccountMeta(140, 10, 110, 0)).toBe(false);
  });
});

describe("resolveAutoSyncBadge", () => {
  const baseSync = {
    status: "synced" as const,
    syncEnabled: true,
    lastSyncedAt: "2026-12-26T00:00:00.000Z",
    conflicts: [],
  };
  const conflictItem = {
    id: "c1",
    title: "Note",
    conflictFileName: "Note (Conflict).md",
    reason: "conflict",
    createdAt: "2026-12-26T00:00:00.000Z",
  };

  it("follows strict 8-level priority order", () => {
    expect(
      resolveAutoSyncBadge(
        { ...baseSync, status: "error", conflicts: [conflictItem] },
        { isDeletionPending: true, isExpired: true, showSyncSpinner: true }
      )
    ).toBe("pausedDeletion");

    expect(
      resolveAutoSyncBadge(
        { ...baseSync, status: "error", conflicts: [conflictItem] },
        { isDeletionPending: false, isExpired: true, showSyncSpinner: true }
      )
    ).toBe("pausedOffline");

    expect(
      resolveAutoSyncBadge(
        { ...baseSync, status: "error", conflicts: [conflictItem] },
        { isDeletionPending: false, isExpired: false, showSyncSpinner: true }
      )
    ).toBe("syncing");

    expect(
      resolveAutoSyncBadge(
        { ...baseSync, status: "error", conflicts: [conflictItem] },
        { isDeletionPending: false, isExpired: false, showSyncSpinner: false }
      )
    ).toBe("error");

    expect(
      resolveAutoSyncBadge(
        { ...baseSync, syncEnabled: false, conflicts: [conflictItem] },
        { isDeletionPending: false, isExpired: false, showSyncSpinner: false }
      )
    ).toBe("syncedWithConflicts");

    expect(
      resolveAutoSyncBadge(
        { ...baseSync, syncEnabled: false, lastSyncedAt: null },
        { isDeletionPending: false, isExpired: false, showSyncSpinner: false }
      )
    ).toBe("paused");

    // Initial login / first-sync 700ms spinner delay window must show pending, never green synced
    expect(
      resolveAutoSyncBadge(
        { ...baseSync, status: "syncing", lastSyncedAt: null },
        { isDeletionPending: false, isExpired: false, showSyncSpinner: false }
      )
    ).toBe("pending");

    expect(
      resolveAutoSyncBadge(baseSync, {
        isDeletionPending: false,
        isExpired: false,
        showSyncSpinner: false,
      })
    ).toBe("synced");
  });
});
