import { describe, expect, it } from "vitest";
import type { SyncSnapshot } from "../types/sync";
import { translate } from "./i18n";
import {
  evaluateStickySyncAlert,
  formatNormalSyncTooltip,
  getAuthExpiredAlertKey,
  isAuthExpiredActive,
  isAuthExpiredDismissed,
  shouldShowSettingsAccountDot,
  shouldShowWelcomeCloudGuide,
} from "./syncAlert";

const t = (key: Parameters<typeof translate>[1], params?: Parameters<typeof translate>[2]) =>
  translate("zh-CN", key, params);

function makeSync(overrides: Partial<SyncSnapshot> = {}): SyncSnapshot {
  return {
    status: "synced",
    region: "cn",
    cloudOrigin: "https://note.daybreaker.cn",
    loggedIn: true,
    syncEnabled: true,
    accountId: "acct-1",
    email: "alice@example.com",
    displayName: "Alice",
    avatarUrl: null,
    createdAt: null,
    deletionScheduledAt: null,
    deletionPending: false,
    authExpiredAt: null,
    dismissedAlertKey: null,
    subscription: {
      status: "active",
      planCode: "pro_yearly",
      provider: "alipay",
      storageQuotaBytes: 1024,
      noteQuotaCount: 2000,
      currentPeriodEnd: "2027-01-01T00:00:00Z",
      writable: true,
    },
    quota: null,
    mcpEnabled: false,
    lastSyncedAt: "2026-12-25T10:00:00.000Z",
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
    featureFlags: {},
    ...overrides,
  };
}

describe("sticky note sync alert and tooltip helpers", () => {
  it("keeps dot normal for logged_out, syncing, synced, and paused", () => {
    expect(evaluateStickySyncAlert(makeSync({ status: "logged_out", loggedIn: false }), t)).toBeNull();
    expect(evaluateStickySyncAlert(makeSync({ status: "syncing" }), t)).toBeNull();
    expect(evaluateStickySyncAlert(makeSync({ status: "synced" }), t)).toBeNull();
    expect(evaluateStickySyncAlert(makeSync({ status: "paused", syncEnabled: false }), t)).toBeNull();
  });

  it("returns red alert for auth_expired, expired_readonly, deletion_pending, and error, and respects dismissal", () => {
    const authExpired = evaluateStickySyncAlert(
      makeSync({
        status: "auth_expired",
        loggedIn: false,
        accountId: null,
        authExpiredAt: "2026-12-25T10:00:00.000Z",
        lastError: "登录凭据已失效",
      }),
      t
    );
    expect(authExpired?.kind).toBe("auth_expired");
    expect(authExpired?.primaryAction).toBe("open_account");

    expect(
      evaluateStickySyncAlert(
        makeSync({
          status: "auth_expired",
          loggedIn: false,
          accountId: null,
          authExpiredAt: "2026-12-25T10:00:00.000Z",
          lastError: "登录凭据已失效",
          dismissedAlertKey: authExpired?.alertKey,
        }),
        t
      )
    ).toBeNull();

    const expired = evaluateStickySyncAlert(
      makeSync({
        status: "expired_readonly",
        subscription: {
          status: "expired",
          planCode: "pro_monthly",
          provider: "alipay",
          storageQuotaBytes: 1024,
          noteQuotaCount: 2000,
          currentPeriodEnd: "2026-12-20T00:00:00Z",
          writable: false,
        },
      }),
      t
    );
    expect(expired?.kind).toBe("expired_readonly");

    const syncErr = evaluateStickySyncAlert(
      makeSync({ status: "error", lastError: "network timeout" }),
      t
    );
    expect(syncErr?.kind).toBe("error");
    expect(syncErr?.primaryAction).toBe("retry_sync");
  });

  it("formats read-only normal tooltips only when logged in", () => {
    expect(formatNormalSyncTooltip(makeSync({ loggedIn: false, status: "logged_out" }), t)).toBeNull();
    expect(formatNormalSyncTooltip(makeSync({ status: "syncing" }), t)).toBe("正在同步");
    expect(
      formatNormalSyncTooltip(
        makeSync({ status: "synced", lastSyncedAt: "2026-12-25T10:00:00.000Z" }),
        t,
        Date.parse("2026-12-25T10:00:20.000Z")
      )
    ).toBe("云同步正常 · 刚刚");
  });

  it("synchronizes auth_expired dismissal across sticky note, settings sidebar, and account banner", () => {
    const expired = makeSync({
      status: "auth_expired",
      loggedIn: false,
      accountId: null,
      authExpiredAt: "2026-12-28T05:00:00.000Z",
      lastError: "登录凭据已失效",
      dismissedAlertKey: null,
    });
    const alertKey = getAuthExpiredAlertKey(expired);

    expect(isAuthExpiredActive(expired)).toBe(true);
    expect(isAuthExpiredDismissed(expired)).toBe(false);
    expect(evaluateStickySyncAlert(expired, t)?.alertKey).toBe(alertKey);
    expect(shouldShowSettingsAccountDot(expired)).toBe(true);
    expect(shouldShowWelcomeCloudGuide(expired, false)).toBe(false);

    const dismissed = { ...expired, dismissedAlertKey: alertKey };
    expect(isAuthExpiredDismissed(dismissed)).toBe(true);
    expect(isAuthExpiredActive(dismissed)).toBe(false);
    expect(evaluateStickySyncAlert(dismissed, t)).toBeNull();
    expect(shouldShowSettingsAccountDot(dismissed)).toBe(false);
  });

  it("shows welcome cloud guide only for fresh logged-out users without active auth alerts", () => {
    const loggedOut = makeSync({ status: "logged_out", loggedIn: false, accountId: null });
    expect(shouldShowWelcomeCloudGuide(loggedOut, false)).toBe(true);
    expect(shouldShowWelcomeCloudGuide(loggedOut, true)).toBe(false);
    expect(shouldShowWelcomeCloudGuide(makeSync({ loggedIn: true }), false)).toBe(false);
    expect(shouldShowWelcomeCloudGuide(null, false)).toBe(false);
  });
});
