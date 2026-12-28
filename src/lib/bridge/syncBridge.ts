import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AlipayWebPayCheckoutResponse,
  AlipayWebPayCloseResponse,
  AlipayWebPayOrderStatusResponse,
  BillingCatalogResponse,
  BillingPlansResponse,
  CloudRegion,
  CreemCheckoutResponse,
  CreemPortalResponse,
  McpOverviewResponse,
  NowPayCheckoutResponse,
  NowPayConsultResponse,
  RedeemCodeResponse,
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

const MOCK_AVATAR_DATA_URL =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80"><rect width="80" height="80" fill="#F4F1EA"/><circle cx="40" cy="40" r="26" fill="#23201A"/><path d="M29 24h12c11 0 18 7 18 16s-7 16-18 16H29V24zm8 7v18h4c6 0 10-4 10-9s-4-9-10-9h-4z" fill="#F8A364"/></svg>'
  );

function buildInitialMockSyncState(): SyncSnapshot {
  const params =
    typeof window !== "undefined"
      ? new URLSearchParams(window.location.search)
      : null;
  const region: CloudRegion =
    params?.get("region") === "global" ? "global" : "cn";
  const preset = params?.get("mockSync");
  const base: SyncSnapshot = {
    status: "logged_out",
    region,
    cloudOrigin: MOCK_ORIGIN[region],
    loggedIn: false,
    syncEnabled: true,
    accountId: null,
    email: null,
    displayName: null,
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
      topLevelMdCount: 3,
      warnings: [],
    },
    preflightDismissed: false,
    conflicts: [],
    warnings: [],
    featureFlags: {},
  };

  if (preset === "auth_expired" || preset === "auth_expired_dismissed") {
    const expiredAt = "2026-12-28T04:00:00.000Z";
    return {
      ...base,
      status: "auth_expired",
      authExpiredAt: expiredAt,
      lastError: "登录凭据已失效，请重新登录 DayNote 账号。",
      dismissedAlertKey:
        preset === "auth_expired_dismissed" ? `auth_expired:${expiredAt}` : null,
    };
  }

  if (preset === "trial") {
    return {
      ...base,
      status: "synced",
      loggedIn: true,
      accountId: "mock-account-1",
      email: "daybreaker@example.com",
      displayName: "Daybreaker",
      avatarUrl: "https://note.daybreaker.cn/v1/avatars/mock",
      avatarDataUrl: MOCK_AVATAR_DATA_URL,
      createdAt: "2026-12-25T00:00:00Z",
      mcpEnabled: true,
      subscription: {
        status: "trial",
        planCode: "trial",
        provider: "trial",
        storageQuotaBytes: 200 * 1024 * 1024,
        noteQuotaCount: 200,
        currentPeriodEnd: "2027-01-01T00:00:00Z",
        writable: true,
      },
      quota: {
        storageUsedBytes: 1 * 1024 * 1024,
        storageQuotaBytes: 200 * 1024 * 1024,
        noteCount: 4,
        noteQuotaCount: 200,
      },
      lastSyncedAt: new Date().toISOString(),
    };
  }

  if (preset === "expired") {
    return {
      ...base,
      status: "expired_readonly",
      loggedIn: true,
      accountId: "mock-account-1",
      email: "daybreaker@example.com",
      displayName: "Daybreaker",
      avatarUrl: "https://note.daybreaker.cn/v1/avatars/mock",
      avatarDataUrl: MOCK_AVATAR_DATA_URL,
      createdAt: "2026-12-10T00:00:00Z",
      mcpEnabled: false,
      subscription: {
        status: "expired",
        planCode: "trial",
        provider: "trial",
        storageQuotaBytes: 200 * 1024 * 1024,
        noteQuotaCount: 200,
        currentPeriodEnd: "2026-12-20T00:00:00Z",
        writable: false,
      },
      quota: {
        storageUsedBytes: 6 * 1024 * 1024,
        storageQuotaBytes: 200 * 1024 * 1024,
        noteCount: 12,
        noteQuotaCount: 200,
      },
      lastSyncedAt: "2026-12-20T00:00:00Z",
    };
  }

  if (preset === "pro") {
    return {
      ...base,
      status: "synced",
      loggedIn: true,
      accountId: "mock-account-1",
      email: "daybreaker@example.com",
      displayName: "Daybreaker",
      avatarUrl: "https://note.daybreaker.cn/v1/avatars/mock",
      avatarDataUrl: MOCK_AVATAR_DATA_URL,
      createdAt: "2026-01-01T00:00:00Z",
      mcpEnabled: true,
      subscription: {
        status: "active",
        planCode: "pro_yearly_earlybird",
        provider: region === "global" ? "creem" : "alipay_nowpay",
        storageQuotaBytes: 1024 * 1024 * 1024,
        noteQuotaCount: 2000,
        currentPeriodEnd: "2027-12-28T00:00:00Z",
        writable: true,
      },
      quota: {
        storageUsedBytes: 18 * 1024 * 1024,
        storageQuotaBytes: 1024 * 1024 * 1024,
        noteCount: 24,
        noteQuotaCount: 2000,
      },
      lastSyncedAt: new Date().toISOString(),
    };
  }

  return base;
}

let mockSyncState: SyncSnapshot = buildInitialMockSyncState();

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
      avatarDataUrl: null,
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

  async dismissAlert(alertKey: string): Promise<SyncSnapshot> {
    return this.dismissSyncAlert(alertKey);
  },

  async getBillingCatalog(region?: CloudRegion): Promise<BillingCatalogResponse> {
    if (isTauri()) {
      return invoke<BillingCatalogResponse>("get_billing_catalog", {
        region: region ?? null,
      });
    }
    const targetRegion: CloudRegion = region ?? mockSyncState.region;
    const trialBytes = 200 * 1024 * 1024;
    const oneGb = 1024 * 1024 * 1024;
    if (targetRegion === "global") {
      return {
        edition: "global",
        currency: "USD",
        trial: { durationDays: 7, noteQuotaCount: 200, storageQuotaBytes: trialBytes },
        pro: { noteQuotaCount: 2000, storageQuotaBytes: oneGb },
        earlyBirdEndsAt: null,
        supportsAutoRenew: true,
        plans: [
          {
            code: "pro_monthly",
            durationDays: 30,
            amountMinor: 499,
            originalAmountMinor: null,
            currency: "USD",
            earlyBird: false,
            recommended: false,
            available: true,
          },
          {
            code: "pro_yearly_earlybird",
            durationDays: 365,
            amountMinor: 1900,
            originalAmountMinor: 2900,
            currency: "USD",
            earlyBird: true,
            recommended: true,
            available: true,
          },
        ],
      };
    }
    return {
      edition: "cn",
      currency: "CNY",
      trial: { durationDays: 7, noteQuotaCount: 200, storageQuotaBytes: trialBytes },
      pro: { noteQuotaCount: 2000, storageQuotaBytes: oneGb },
      earlyBirdEndsAt: "2027-03-01T00:00:00+08:00",
      supportsAutoRenew: false,
      plans: [
        {
          code: "pro_monthly",
          durationDays: 30,
          amountMinor: 900,
          originalAmountMinor: null,
          currency: "CNY",
          earlyBird: false,
          recommended: false,
          available: true,
        },
        {
          code: "pro_quarterly",
          durationDays: 90,
          amountMinor: 2400,
          originalAmountMinor: null,
          currency: "CNY",
          earlyBird: false,
          recommended: false,
          available: true,
        },
        {
          code: "pro_yearly_earlybird",
          durationDays: 365,
          amountMinor: 4900,
          originalAmountMinor: 6800,
          currency: "CNY",
          earlyBird: true,
          recommended: true,
          available: true,
        },
      ],
    };
  },

  async getBillingPlans(): Promise<BillingPlansResponse> {
    if (isTauri()) {
      return invoke<BillingPlansResponse>("get_billing_plans");
    }
    const isActivePro = Boolean(
      mockSyncState.subscription &&
        (mockSyncState.subscription.status === "active" ||
          mockSyncState.subscription.status === "canceled") &&
        Date.parse(mockSyncState.subscription.currentPeriodEnd) > Date.now()
    );
    if (mockSyncState.region === "global") {
      return {
        edition: "global",
        currency: "USD",
        creemEnabled: true,
        creemMode: "mock",
        canPurchaseCreem: !isActivePro,
        canManageCreemPortal:
          mockSyncState.subscription?.provider === "creem",
        blockedReason: isActivePro ? "ALREADY_ACTIVE_SUBSCRIPTION" : null,
        supportsAutoRenew: true,
        plans: [
          {
            planCode: "pro_monthly",
            durationDays: 30,
            amountCents: 499,
            originalAmountCents: null,
            earlyBird: false,
            available: true,
          },
          {
            planCode: "pro_yearly_earlybird",
            durationDays: 365,
            amountCents: 1900,
            originalAmountCents: 2900,
            earlyBird: true,
            available: true,
          },
        ],
        subscription: mockSyncState.subscription,
      };
    }
    return {
      edition: "cn",
      currency: "CNY",
      nowPayEnabled: false,
      nowPayMode: "disabled",
      capabilityStatus: null,
      canPurchaseNowPay: false,
      alipayWebPayEnabled: true,
      alipayWebPayMode: "sandbox",
      canPurchaseAlipayWebPay: true,
      blockedReason: null,
      supportsAutoRenew: false,
      chargingOptions: [],
      skus: [
        { skuCode: "pro_monthly", durationDays: 30, amountFen: 900 },
        {
          skuCode: "pro_quarterly",
          durationDays: 90,
          amountFen: 2400,
        },
        {
          skuCode: "pro_yearly_earlybird",
          durationDays: 365,
          amountFen: 4900,
          originalAmountFen: 6800,
          earlyBird: true,
        },
      ],
      subscription: mockSyncState.subscription,
    };
  },

  async createNowPayCheckout(
    skuCode: string,
    skuId?: string
  ): Promise<NowPayCheckoutResponse> {
    if (isTauri()) {
      return invoke<NowPayCheckoutResponse>("create_nowpay_checkout", {
        skuCode,
        skuId: skuId ?? null,
      });
    }
    const amountMap: Record<string, number> = {
      pro_monthly: 900,
      pro_quarterly: 2400,
      pro_yearly: 6800,
      pro_yearly_earlybird: 4900,
    };
    const outOrderNo = `MOCK-${Date.now()}`;
    return {
      checkout: {
        outOrderNo,
        skuCode,
        amountFen: amountMap[skuCode] ?? 4900,
        checkoutUrl: `https://note.daybreaker.cn/mock-alipay?order=${outOrderNo}`,
        purchaseQrCode: `https://qr.alipay.com/bax-mock-${outOrderNo}`,
      },
    };
  },

  async consultNowPayEntitlement(
    outOrderNo?: string
  ): Promise<NowPayConsultResponse> {
    if (isTauri()) {
      return invoke<NowPayConsultResponse>("consult_nowpay_entitlement", {
        outOrderNo: outOrderNo ?? null,
      });
    }
    return {
      consulted: true,
      active: false,
      subscription: mockSyncState.subscription,
    };
  },

  async createAlipayWebPayCheckout(
    skuCode: string,
    displayMode: "qr" | "page" = "qr",
    qrcodeWidth = 220
  ): Promise<AlipayWebPayCheckoutResponse> {
    if (isTauri()) {
      return invoke<AlipayWebPayCheckoutResponse>(
        "create_alipay_webpay_checkout",
        {
          skuCode,
          displayMode,
          qrcodeWidth,
        }
      );
    }
    const amountMap: Record<string, number> = {
      pro_monthly: 900,
      pro_quarterly: 2400,
      pro_yearly: 6800,
      pro_yearly_earlybird: 4900,
    };
    const daysMap: Record<string, number> = {
      pro_monthly: 30,
      pro_quarterly: 90,
      pro_yearly: 365,
      pro_yearly_earlybird: 365,
    };
    const outOrderNo = `dn_wp_mock_${Date.now()}`;
    return {
      checkout: {
        outOrderNo,
        skuCode,
        amountFen: amountMap[skuCode] ?? 4900,
        durationDays: daysMap[skuCode] ?? 365,
        displayMode,
        paymentHtml:
          '<form method="post" action="https://openapi-sandbox.dl.alipaydev.com/gateway.do"></form>',
        fallbackPageHtml: null,
        returnUrl: "https://note-test.daybreaker.cn/billing/alipay/return",
      },
    };
  },

  async queryAlipayWebPayOrderStatus(
    outOrderNo: string
  ): Promise<AlipayWebPayOrderStatusResponse> {
    if (isTauri()) {
      return invoke<AlipayWebPayOrderStatusResponse>(
        "query_alipay_webpay_order_status",
        { outOrderNo }
      );
    }
    return {
      outOrderNo,
      orderStatus: "pending",
      tradeStatus: "WAIT_BUYER_PAY",
      externalOrderId: null,
      subscription: mockSyncState.subscription,
    };
  },

  async closeAlipayWebPayOrder(
    outOrderNo: string
  ): Promise<AlipayWebPayCloseResponse> {
    if (isTauri()) {
      return invoke<AlipayWebPayCloseResponse>("close_alipay_webpay_order", {
        outOrderNo,
      });
    }
    return {
      outOrderNo,
      closed: true,
      orderStatus: "failed",
    };
  },

  async createCreemCheckout(planCode: string): Promise<CreemCheckoutResponse> {
    if (isTauri()) {
      return invoke<CreemCheckoutResponse>("create_creem_checkout", {
        planCode,
      });
    }
    return {
      checkout: {
        checkoutUrl: `https://note-global.daybreaker.cn/?tab=billing&plan=${encodeURIComponent(planCode)}`,
      },
    };
  },

  async createCreemPortal(): Promise<CreemPortalResponse> {
    if (isTauri()) {
      return invoke<CreemPortalResponse>("create_creem_portal");
    }
    return {
      portalUrl: "https://note-global.daybreaker.cn/?tab=billing",
    };
  },

  async redeemCode(code: string): Promise<RedeemCodeResponse> {
    if (isTauri()) {
      return invoke<RedeemCodeResponse>("redeem_code", { code });
    }
    const trimmed = code.trim();
    if (trimmed.length < 4) {
      throw new Error("请输入有效的兑换码");
    }
    const nextSub = {
      status: "active",
      planCode: "pro_yearly",
      provider: "redemption",
      storageQuotaBytes: 1024 * 1024 * 1024,
      noteQuotaCount: 2000,
      currentPeriodEnd: new Date(
        Date.now() + 365 * 24 * 3600 * 1000
      ).toISOString(),
      writable: true,
    };
    mockSyncState = {
      ...mockSyncState,
      status: "synced",
      subscription: nextSub,
    };
    emitMockSync();
    return { subscription: nextSub };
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
