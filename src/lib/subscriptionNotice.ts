import type { SyncSnapshot } from "../types/sync";

export const TRIAL_NOTICE_WINDOW_MS = 48 * 60 * 60 * 1000;
export const PASS_NOTICE_WINDOW_MS = 72 * 60 * 60 * 1000;
const DAY_MS = 24 * 60 * 60 * 1000;

export type SubscriptionNoticeKind =
  | "trial_ending"
  | "pass_ending"
  | "canceled"
  | "expired";

export interface SubscriptionNoticeState {
  kind: SubscriptionNoticeKind;
  storageKey: string;
  periodEndDate: string;
  daysLeft: number;
}

export function formatPeriodEndDate(iso: string | undefined): string {
  if (!iso) return "none";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) {
    const fallback = iso.slice(0, 10).trim();
    return fallback || "none";
  }
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
}

export function buildSubscriptionNoticeDismissKey(
  accountId: string | null | undefined,
  status: string,
  periodEndDate: string
): string {
  return `daynote_sub_notice_dismissed:${accountId || "unknown"}:${status}:${periodEndDate}`;
}

/**
 * Evaluates whether the signed-in Account settings panel should render a
 * restrained, dismissible subscription status notice.
 *
 * Rules:
 * - Pure local mode (`!sync?.loggedIn`): always returns `null`.
 * - Deletion cooling-off period: returns `null` (dedicated deletion banner takes precedence).
 * - Expired / read-only (`expired_readonly` or `!subscription.writable`): returns `"expired"`.
 * - Trial ending soon (`status === "trial"` and `0 < remaining <= 48h`): returns `"trial_ending"`.
 * - Non-Creem one-time pass ending soon (`status === "active"`, `provider !== "creem"`,
 *   and `0 < remaining <= 72h`): returns `"pass_ending"`.
 * - Creem auto-renewing active subscriptions: always returns `null`.
 */
export function evaluateSubscriptionNotice(
  sync: SyncSnapshot | null | undefined,
  nowMs: number = Date.now()
): SubscriptionNoticeState | null {
  if (!sync?.loggedIn) return null;
  if (sync.deletionPending || sync.status === "deletion_pending") return null;

  const sub = sync.subscription;
  const periodEndDate = formatPeriodEndDate(sub?.currentPeriodEnd);

  const isExpired =
    sync.status === "expired_readonly" || (sub !== null && !sub.writable);
  if (isExpired) {
    const statusKey = sub?.status || "expired";
    return {
      kind: "expired",
      storageKey: buildSubscriptionNoticeDismissKey(
        sync.accountId,
        statusKey,
        periodEndDate
      ),
      periodEndDate,
      daysLeft: 0,
    };
  }

  if (!sub?.currentPeriodEnd) return null;
  const endMs = Date.parse(sub.currentPeriodEnd);
  if (Number.isNaN(endMs)) return null;

  const remainingMs = endMs - nowMs;
  if (remainingMs <= 0) return null;

  if (sub.status === "canceled") {
    return {
      kind: "canceled",
      storageKey: buildSubscriptionNoticeDismissKey(
        sync.accountId,
        "canceled",
        periodEndDate
      ),
      periodEndDate,
      daysLeft: Math.max(1, Math.ceil(remainingMs / DAY_MS)),
    };
  }

  if (sub.status === "trial" && remainingMs <= TRIAL_NOTICE_WINDOW_MS) {
    return {
      kind: "trial_ending",
      storageKey: buildSubscriptionNoticeDismissKey(
        sync.accountId,
        "trial",
        periodEndDate
      ),
      periodEndDate,
      daysLeft: Math.max(1, Math.ceil(remainingMs / DAY_MS)),
    };
  }

  const provider = (sub.provider ?? "").trim().toLowerCase();
  if (
    sub.status === "active" &&
    provider !== "creem" &&
    remainingMs <= PASS_NOTICE_WINDOW_MS
  ) {
    return {
      kind: "pass_ending",
      storageKey: buildSubscriptionNoticeDismissKey(
        sync.accountId,
        "active",
        periodEndDate
      ),
      periodEndDate,
      daysLeft: Math.max(1, Math.ceil(remainingMs / DAY_MS)),
    };
  }

  return null;
}

export function isSubscriptionNoticeDismissed(
  storageKey: string,
  storage: Pick<Storage, "getItem"> | null | undefined =
    typeof window !== "undefined" ? window.localStorage : null
): boolean {
  if (!storage) return false;
  try {
    return storage.getItem(storageKey) === "1";
  } catch {
    return false;
  }
}

export function dismissSubscriptionNotice(
  storageKey: string,
  storage: Pick<Storage, "setItem"> | null | undefined =
    typeof window !== "undefined" ? window.localStorage : null
): void {
  if (!storage) return;
  try {
    storage.setItem(storageKey, "1");
  } catch {
    // Ignore storage quota or private mode errors.
  }
}
