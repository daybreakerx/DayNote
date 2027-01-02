import { describe, expect, it } from "vitest";
import type {
  BillingCatalogResponse,
  BillingPlansResponse,
  SyncSnapshot,
} from "../types/sync";
import {
  computeEarlyBirdCountdown,
  formatMinorAmount,
  formatMonthlyEquivalent,
  isActiveTrialSubscription,
  isDirectImageUrl,
  mergeDesktopPlans,
  pickCatalogAnchorPlan,
  resolveBillingViewMode,
} from "./billingHelpers";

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
    avatarDataUrl: null,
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
      topLevelMdCount: 1,
      warnings: [],
    },
    preflightDismissed: false,
    conflicts: [],
    featureFlags: {},
    ...overrides,
  };
}

describe("billingHelpers", () => {
  it("recognizes direct image URLs including Alipay show.htm QR endpoints", () => {
    expect(isDirectImageUrl("data:image/png;base64,abc")).toBe(true);
    expect(isDirectImageUrl("https://cdn.example.com/qr.png")).toBe(true);
    expect(
      isDirectImageUrl("https://mobilecodec.alipay.com/show.htm?code=abc123")
    ).toBe(true);
    expect(
      isDirectImageUrl("https://qr.alipay.com/paipai/show.htm?code=xyz999")
    ).toBe(true);
    expect(isDirectImageUrl("https://mobilecodec.alipay.com/show.htm")).toBe(
      false
    );
    expect(isDirectImageUrl("https://qr.alipay.com/bax123456")).toBe(false);
    expect(isDirectImageUrl("http://cdn.example.com/qr.png")).toBe(false);
  });

  it("formats prices, monthly equivalents, and early-bird countdown", () => {
    expect(formatMinorAmount(7900, "CNY")).toBe("¥79");
    expect(formatMinorAmount(1950, "USD")).toBe("$19.50");
    expect(formatMonthlyEquivalent(7900, 365, "CNY")).toBe("¥6.6");
    expect(formatMonthlyEquivalent(1200, 30, "CNY")).toBeNull();

    const now = Date.parse("2026-12-20T00:00:00.000Z");
    expect(
      computeEarlyBirdCountdown("2026-12-25T12:00:00.000Z", now)
    ).toEqual({ days: 5, hours: 12 });
    expect(
      computeEarlyBirdCountdown("2026-12-19T00:00:00.000Z", now)
    ).toBeNull();
  });

  it("resolves pro_active vs upgrade_eligible modes accurately", () => {
    const now = Date.parse("2026-12-28T00:00:00.000Z");
    expect(
      resolveBillingViewMode(
        makeSync({
          subscription: {
            status: "trial",
            planCode: "trial",
            provider: "trial",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2027-01-03T00:00:00.000Z",
            writable: true,
          },
        }),
        now
      )
    ).toBe("upgrade_eligible");

    expect(
      resolveBillingViewMode(
        makeSync({
          subscription: {
            status: "active",
            planCode: "pro_yearly",
            provider: "alipay_nowpay",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2027-12-28T00:00:00.000Z",
            writable: true,
          },
        }),
        now
      )
    ).toBe("pro_active");

    expect(
      resolveBillingViewMode(
        makeSync({
          subscription: {
            status: "canceled",
            planCode: "pro_monthly",
            provider: "creem",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2026-12-20T00:00:00.000Z",
            writable: false,
          },
        }),
        now
      )
    ).toBe("upgrade_eligible");
  });

  it("distinguishes active trials from expired trial subscriptions", () => {
    const now = Date.parse("2026-12-30T00:00:00.000Z");
    expect(
      isActiveTrialSubscription(
        makeSync({
          status: "synced",
          subscription: {
            status: "trial",
            planCode: "trial",
            provider: "trial",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2027-01-03T00:00:00.000Z",
            writable: true,
          },
        }),
        now
      )
    ).toBe(true);

    expect(
      isActiveTrialSubscription(
        makeSync({
          status: "expired_readonly",
          subscription: {
            status: "trial",
            planCode: "trial",
            provider: "trial",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2026-12-29T00:00:00.000Z",
            writable: false,
          },
        }),
        now
      )
    ).toBe(false);

    expect(
      isActiveTrialSubscription(
        makeSync({
          status: "synced",
          subscription: {
            status: "trial",
            planCode: "trial",
            provider: "trial",
            storageQuotaBytes: 1024,
            noteQuotaCount: 2000,
            currentPeriodEnd: "2026-12-29T00:00:00.000Z",
            writable: true,
          },
        }),
        now
      )
    ).toBe(false);
  });

  it("merges server catalog pricing with authenticated plans and picks anchor plan", () => {
    const catalog: BillingCatalogResponse = {
      edition: "cn",
      currency: "CNY",
      trial: { durationDays: 7, noteQuotaCount: 2000, storageQuotaBytes: 1024 },
      pro: { noteQuotaCount: 2000, storageQuotaBytes: 1024 },
      earlyBirdEndsAt: "2026-12-31T15:59:59.000Z",
      supportsAutoRenew: false,
      plans: [
        {
          code: "pro_monthly",
          durationDays: 30,
          amountMinor: 1200,
          originalAmountMinor: null,
          currency: "CNY",
          earlyBird: false,
          recommended: false,
          available: true,
        },
        {
          code: "pro_yearly_earlybird",
          durationDays: 365,
          amountMinor: 7900,
          originalAmountMinor: 9900,
          currency: "CNY",
          earlyBird: true,
          recommended: true,
          available: true,
        },
      ],
    };

    const plansRes: BillingPlansResponse = {
      edition: "cn",
      currency: "CNY",
      canPurchaseNowPay: true,
      chargingOptions: [
        { skuCode: "pro_yearly_earlybird", skuId: "sku-eb-001", amountFen: 7900 },
      ],
      subscription: null,
    };

    const merged = mergeDesktopPlans(catalog, plansRes, "cn");
    expect(merged).toHaveLength(2);
    expect(merged[1].skuId).toBe("sku-eb-001");
    expect(merged[1].earlyBird).toBe(true);
    expect(pickCatalogAnchorPlan(catalog)?.code).toBe("pro_yearly_earlybird");
  });
});
