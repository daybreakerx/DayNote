import type { SyncSnapshot } from "../types/sync";
import type { TranslationKey, TranslationParams } from "./i18n";

export type StickySyncAlertKind =
  | "auth_expired"
  | "expired_readonly"
  | "deletion_pending"
  | "error";

export interface StickySyncAlert {
  kind: StickySyncAlertKind;
  alertKey: string;
  title: string;
  description: string;
  primaryActionLabel: string;
  primaryAction: "open_account" | "retry_sync";
}

type TranslateFn = (key: TranslationKey, params?: TranslationParams) => string;

function formatRelativeSyncTime(
  iso: string | null | undefined,
  t: TranslateFn,
  nowMs: number = Date.now()
): string {
  if (!iso) return "";
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "";
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 60) return t("account.justNow");
  if (diffSec < 3600) {
    return t("account.minutesAgo", { count: Math.floor(diffSec / 60) });
  }
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/**
 * Evaluates whether the sticky-note header dot should turn red and display an
 * interactive alert tooltip. Returns `null` when healthy, syncing, paused, pure
 * local (`logged_out`), or dismissed by the user for the current alert key.
 */
export function evaluateStickySyncAlert(
  sync: SyncSnapshot | null | undefined,
  t: TranslateFn
): StickySyncAlert | null {
  if (!sync) return null;

  let candidate: StickySyncAlert | null = null;

  if (sync.status === "auth_expired") {
    const key = `auth_expired:${sync.authExpiredAt || sync.lastError || "expired"}`;
    candidate = {
      kind: "auth_expired",
      alertKey: key,
      title: t("note.syncAlert.authExpiredTitle"),
      description: sync.lastError || t("note.syncAlert.authExpiredDesc"),
      primaryActionLabel: t("note.syncAlert.reSignIn"),
      primaryAction: "open_account",
    };
  } else if (sync.loggedIn && (sync.deletionPending || sync.status === "deletion_pending")) {
    const key = `deletion_pending:${sync.accountId || "acct"}:${sync.deletionScheduledAt || "pending"}`;
    candidate = {
      kind: "deletion_pending",
      alertKey: key,
      title: t("note.syncAlert.deletionPendingTitle"),
      description: t("note.syncAlert.deletionPendingDesc"),
      primaryActionLabel: t("note.syncAlert.openAccount"),
      primaryAction: "open_account",
    };
  } else if (
    sync.loggedIn &&
    (sync.status === "expired_readonly" ||
      (sync.subscription !== null && !sync.subscription.writable))
  ) {
    const periodEnd = sync.subscription?.currentPeriodEnd?.slice(0, 10) || "none";
    const key = `expired_readonly:${sync.accountId || "acct"}:${periodEnd}`;
    candidate = {
      kind: "expired_readonly",
      alertKey: key,
      title: t("note.syncAlert.expiredTitle"),
      description: t("note.syncAlert.expiredDesc"),
      primaryActionLabel: t("note.syncAlert.viewPlans"),
      primaryAction: "open_account",
    };
  } else if (sync.loggedIn && sync.status === "error") {
    const errBucket = (sync.lastError || "unknown").trim().slice(0, 80);
    const key = `error:${sync.accountId || "acct"}:${errBucket}`;
    candidate = {
      kind: "error",
      alertKey: key,
      title: t("note.syncAlert.errorTitle"),
      description: sync.lastError || t("note.syncAlert.errorDesc"),
      primaryActionLabel: t("note.syncAlert.retry"),
      primaryAction: "retry_sync",
    };
  }

  if (!candidate) return null;
  if (sync.dismissedAlertKey && sync.dismissedAlertKey === candidate.alertKey) {
    return null;
  }
  return candidate;
}

/**
 * Formats the read-only tooltip shown on the normal (non-red) tab color dot.
 * Returns `null` when signed out (pure local mode) so offline users see no sync noise.
 */
export function formatNormalSyncTooltip(
  sync: SyncSnapshot | null | undefined,
  t: TranslateFn,
  nowMs: number = Date.now()
): string | null {
  if (!sync || !sync.loggedIn) return null;
  if (sync.status === "syncing") {
    return t("note.syncTooltip.syncing");
  }
  if (sync.status === "paused" || !sync.syncEnabled) {
    return t("note.syncTooltip.paused");
  }
  const rel = formatRelativeSyncTime(sync.lastSyncedAt, t, nowMs);
  if (rel) {
    return t("note.syncTooltip.syncedAt", { time: rel });
  }
  return t("note.syncTooltip.synced");
}
