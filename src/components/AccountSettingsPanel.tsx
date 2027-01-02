import { useEffect, useState } from "react";
import { noteBridge, syncBridge, telemetryBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
import {
  dismissSubscriptionNotice,
  evaluateSubscriptionNotice,
  isSubscriptionNoticeDismissed,
} from "../lib/subscriptionNotice";
import { useDelayedSyncing } from "../lib/syncHelpers";
import type { BillingCatalogResponse, SyncSnapshot } from "../types/sync";
import { DesktopBillingSection } from "./DesktopBillingSection";
import { AccountLoggedOutCard } from "./settings/account/AccountLoggedOutCard";
import { AccountProfileCard } from "./settings/account/AccountProfileCard";
import { AccountSyncStatusCard } from "./settings/account/AccountSyncStatusCard";
import { ACCOUNT_THEME } from "./settings/account/accountHelpers";

export {
  type AutoSyncBadgeKind,
  resolveAutoSyncBadge,
  shouldStackAccountMeta,
} from "./settings/account/accountHelpers";

interface AccountSettingsPanelProps {
  sync: SyncSnapshot | null;
  onSyncChange: (next: SyncSnapshot) => void;
  onNavigateGeneral: () => void;
  isFirstRunOnboarding?: boolean;
}

export function AccountSettingsPanel({
  sync,
  onSyncChange,
  onNavigateGeneral,
  isFirstRunOnboarding = false,
}: AccountSettingsPanelProps) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [offlineCatalog, setOfflineCatalog] =
    useState<BillingCatalogResponse | null>(null);
  const [dismissedNoticeKeys, setDismissedNoticeKeys] = useState<
    Record<string, boolean>
  >({});
  const showSyncSpinner = useDelayedSyncing(sync?.status === "syncing");

  const subscriptionNotice = evaluateSubscriptionNotice(sync);
  const showSubscriptionNotice =
    subscriptionNotice !== null &&
    !dismissedNoticeKeys[subscriptionNotice.storageKey] &&
    !isSubscriptionNoticeDismissed(subscriptionNotice.storageKey);

  const handleDismissSubscriptionNotice = () => {
    if (!subscriptionNotice) return;
    dismissSubscriptionNotice(subscriptionNotice.storageKey);
    setDismissedNoticeKeys((prev) => ({
      ...prev,
      [subscriptionNotice.storageKey]: true,
    }));
  };

  // Fetch public catalog price anchor for logged-out conversion banner
  const region = sync?.region ?? "cn";
  const isLoggedIn = Boolean(sync?.loggedIn);
  const syncReady = sync !== null;

  useEffect(() => {
    if (!syncReady || isLoggedIn) return;
    void telemetryBridge.recordCloudOnboardingShown(
      isFirstRunOnboarding ? "first_run_settings" : "account_tab"
    );
  }, [syncReady, isLoggedIn, isFirstRunOnboarding]);

  useEffect(() => {
    if (isLoggedIn) return;
    let active = true;
    void syncBridge
      .getBillingCatalog(region)
      .then((cat) => {
        if (active) setOfflineCatalog(cat);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [isLoggedIn, region]);

  if (!sync) {
    return (
      <div
        className="flex h-40 items-center justify-center text-xs"
        style={{ color: ACCOUNT_THEME.muted }}
      >
        {t("account.loading")}
      </div>
    );
  }

  const runAction = async (fn: () => Promise<SyncSnapshot>) => {
    setBusy(true);
    setActionError(null);
    try {
      const next = await fn();
      onSyncChange(next);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenExternal = (path: string) => {
    const base = sync.cloudOrigin.replace(/\/+$/, "");
    void noteBridge.openExternalUrl(`${base}${path}`).catch(() => {});
  };

  if (!sync.loggedIn) {
    return (
      <AccountLoggedOutCard
        sync={sync}
        busy={busy}
        actionError={actionError}
        offlineCatalog={offlineCatalog}
        runAction={runAction}
      />
    );
  }

  const isExpired =
    sync.status === "expired_readonly" ||
    (sync.subscription !== null && !sync.subscription.writable);
  const isSyncing = sync.status === "syncing";
  // 是否处于注销冷静期：以后端独立标记为准。
  // 不能只看「有没有计划清除时间」——云端返回 ACCOUNT_DELETION_PENDING 时
  // deletionScheduledAt 是可选的，缺少时间不代表不在冷静期。
  const isDeletionPending =
    sync.deletionPending || sync.status === "deletion_pending";

  return (
    <div>
      <AccountProfileCard
        sync={sync}
        busy={busy}
        isExpired={isExpired}
        isSyncing={isSyncing}
        isDeletionPending={isDeletionPending}
        showSyncSpinner={showSyncSpinner}
        subscriptionNotice={subscriptionNotice}
        showSubscriptionNotice={showSubscriptionNotice}
        onDismissSubscriptionNotice={handleDismissSubscriptionNotice}
        onOpenExternal={handleOpenExternal}
        runAction={runAction}
      />

      <AccountSyncStatusCard
        sync={sync}
        busy={busy}
        actionError={actionError}
        isExpired={isExpired}
        isSyncing={isSyncing}
        isDeletionPending={isDeletionPending}
        showSyncSpinner={showSyncSpinner}
        onNavigateGeneral={onNavigateGeneral}
        runAction={runAction}
      />

      {!isDeletionPending && (
        <DesktopBillingSection sync={sync} onSyncChange={onSyncChange} />
      )}
    </div>
  );
}
