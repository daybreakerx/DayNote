import { describe, expect, it } from "vitest";
import type { SyncSnapshot } from "../types/sync";
import {
  buildSubscriptionNoticeDismissKey,
  dismissSubscriptionNotice,
  evaluateSubscriptionNotice,
  isSubscriptionNoticeDismissed,
} from "./subscriptionNotice";

const BASE_NOW = Date.parse("2026-12-25T12:00:00.000Z");

function makeSnapshot(overrides: Partial<SyncSnapshot> = {}): SyncSnapshot {
  return {
    status: "synced",
    region: "cn",
    cloudOrigin: "https://note.daybreaker.cn",
    loggedIn: true,
    syncEnabled: true,
    accountId: "acct-123",
    email: "user@example.com",
    displayName: "Daybreaker",
    avatarUrl: null,
    createdAt: "2026-01-01T00:00:00.000Z",
    deletionScheduledAt: null,
    deletionPending: false,
    subscription: {
      status: "active",
      planCode: "pro_monthly",
      provider: "alipay",
      storageQuotaBytes: 1024 * 1024 * 1024,
      noteQuotaCount: 2000,
      currentPeriodEnd: "2027-01-25T12:00:00.000Z",
      writable: true,
    },
    quota: null,
    mcpEnabled: false,
    lastSyncedAt: null,
    lastError: null,
    preflight: {
      hasWarnings: false,
      hasObsidianDir: false,
      hasGitDir: false,
      extraSubdirCount: 0,
      topLevelMdCount: 1,
      warnings: [],
    },
    preflightDismissed: false,
    conflicts: [],
    ...overrides,
  };
}

describe("evaluateSubscriptionNotice", () => {
  it("returns null in pure local offline mode", () => {
    expect(evaluateSubscriptionNotice(null, BASE_NOW)).toBeNull();
    expect(
      evaluateSubscriptionNotice(makeSnapshot({ loggedIn: false }), BASE_NOW)
    ).toBeNull();
  });

  it("returns null during deletion cooling-off period", () => {
    const snap = makeSnapshot({
      deletionPending: true,
      status: "deletion_pending",
      subscription: {
        status: "expired",
        planCode: "pro_monthly",
        provider: "alipay",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: "2026-12-20T00:00:00.000Z",
        writable: false,
      },
    });
    expect(evaluateSubscriptionNotice(snap, BASE_NOW)).toBeNull();
  });

  it("shows trial_ending only when remaining time is within 48 hours", () => {
    const over48h = makeSnapshot({
      subscription: {
        status: "trial",
        planCode: "trial",
        provider: "trial",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 49 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    expect(evaluateSubscriptionNotice(over48h, BASE_NOW)).toBeNull();

    const within48h = makeSnapshot({
      subscription: {
        status: "trial",
        planCode: "trial",
        provider: "trial",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 30 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    const notice = evaluateSubscriptionNotice(within48h, BASE_NOW);
    expect(notice?.kind).toBe("trial_ending");
    expect(notice?.daysLeft).toBe(2);
    expect(notice?.storageKey).toBe(
      `daynote_sub_notice_dismissed:acct-123:trial:${notice?.periodEndDate}`
    );
  });

  it("shows pass_ending for non-Creem active subscriptions within 72 hours, never for Creem", () => {
    const alipayOver72h = makeSnapshot({
      subscription: {
        status: "active",
        planCode: "pro_monthly",
        provider: "alipay",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 80 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    expect(evaluateSubscriptionNotice(alipayOver72h, BASE_NOW)).toBeNull();

    const alipayWithin72h = makeSnapshot({
      subscription: {
        status: "active",
        planCode: "pro_monthly",
        provider: "alipay",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 50 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    const notice = evaluateSubscriptionNotice(alipayWithin72h, BASE_NOW);
    expect(notice?.kind).toBe("pass_ending");
    expect(notice?.daysLeft).toBe(3);

    const creemWithin24h = makeSnapshot({
      region: "global",
      subscription: {
        status: "active",
        planCode: "pro_monthly",
        provider: "creem",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 24 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    expect(evaluateSubscriptionNotice(creemWithin24h, BASE_NOW)).toBeNull();
  });

  it("shows canceled notice when auto-renewal is canceled but still writable", () => {
    const canceled = makeSnapshot({
      region: "global",
      subscription: {
        status: "canceled",
        planCode: "pro_monthly",
        provider: "creem",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW + 10 * 24 * 3600 * 1000).toISOString(),
        writable: true,
      },
    });
    const notice = evaluateSubscriptionNotice(canceled, BASE_NOW);
    expect(notice?.kind).toBe("canceled");
    expect(notice?.daysLeft).toBe(10);
    expect(notice?.storageKey).toBe(
      `daynote_sub_notice_dismissed:acct-123:canceled:${notice?.periodEndDate}`
    );

    const expiredCanceled = makeSnapshot({
      region: "global",
      status: "expired_readonly",
      subscription: {
        status: "canceled",
        planCode: "pro_monthly",
        provider: "creem",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: new Date(BASE_NOW - 24 * 3600 * 1000).toISOString(),
        writable: false,
      },
    });
    expect(evaluateSubscriptionNotice(expiredCanceled, BASE_NOW)?.kind).toBe("expired");
  });

  it("shows expired notice for expired or unwritable past_due subscriptions", () => {
    const expired = makeSnapshot({
      status: "expired_readonly",
      subscription: {
        status: "expired",
        planCode: "pro_monthly",
        provider: "alipay",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: "2026-12-20T00:00:00.000Z",
        writable: false,
      },
    });
    const expiredNotice = evaluateSubscriptionNotice(expired, BASE_NOW);
    expect(expiredNotice?.kind).toBe("expired");
    expect(expiredNotice?.storageKey).toBe(
      `daynote_sub_notice_dismissed:acct-123:expired:${expiredNotice?.periodEndDate}`
    );

    const pastDueUnwritable = makeSnapshot({
      status: "synced",
      subscription: {
        status: "past_due",
        planCode: "pro_monthly",
        provider: "creem",
        storageQuotaBytes: 1024,
        noteQuotaCount: 100,
        currentPeriodEnd: "2026-12-20T00:00:00.000Z",
        writable: false,
      },
    });
    const pastDueNotice = evaluateSubscriptionNotice(pastDueUnwritable, BASE_NOW);
    expect(pastDueNotice?.kind).toBe("expired");
    expect(pastDueNotice?.storageKey).toContain(":past_due:");
  });

  it("persists dismissal per accountId + status + periodEndDate without reappearing in the same cycle", () => {
    const store = new Map<string, string>();
    const fakeStorage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => {
        store.set(k, v);
      },
    };

    const key1 = buildSubscriptionNoticeDismissKey("acct-1", "trial", "2026-12-27");
    const keyNextState = buildSubscriptionNoticeDismissKey("acct-1", "expired", "2026-12-27");
    const keyNextCycle = buildSubscriptionNoticeDismissKey("acct-1", "active", "2027-01-27");

    expect(isSubscriptionNoticeDismissed(key1, fakeStorage)).toBe(false);
    dismissSubscriptionNotice(key1, fakeStorage);
    expect(isSubscriptionNoticeDismissed(key1, fakeStorage)).toBe(true);
    expect(isSubscriptionNoticeDismissed(keyNextState, fakeStorage)).toBe(false);
    expect(isSubscriptionNoticeDismissed(keyNextCycle, fakeStorage)).toBe(false);
  });
});
