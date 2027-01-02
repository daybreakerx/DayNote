import { formatBytes, formatDateOnly } from "../../../lib/formatters";
import type { TranslationKey, TranslationParams } from "../../../lib/i18n";
import {
  GHOST_BUTTON_CLASS as BASE_GHOST_BUTTON_CLASS,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS as BASE_PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS as BASE_SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  WARM_THEME,
} from "../../../lib/uiTheme";
import type { SyncSnapshot } from "../../../types/sync";

export const ACCOUNT_THEME = WARM_THEME;

export {
  formatBytes,
  formatDateOnly,
  GROUP_TITLE_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
};

export const PRIMARY_BUTTON_CLASS = `${BASE_PRIMARY_BUTTON_CLASS} whitespace-nowrap shrink-0`;

export const SECONDARY_BUTTON_CLASS = `${BASE_SECONDARY_BUTTON_CLASS} whitespace-nowrap shrink-0`;

export const GHOST_BUTTON_CLASS = `${BASE_GHOST_BUTTON_CLASS} whitespace-nowrap shrink-0`;

export type AutoSyncBadgeKind =
  | "pausedDeletion"
  | "pausedOffline"
  | "syncing"
  | "error"
  | "syncedWithConflicts"
  | "paused"
  | "pending"
  | "synced";

export function resolveAutoSyncBadge(
  sync: Pick<
    SyncSnapshot,
    "status" | "syncEnabled" | "lastSyncedAt" | "conflicts"
  >,
  options: {
    isDeletionPending: boolean;
    isExpired: boolean;
    showSyncSpinner: boolean;
  }
): AutoSyncBadgeKind {
  if (options.isDeletionPending) return "pausedDeletion";
  if (options.isExpired) return "pausedOffline";
  if (options.showSyncSpinner) return "syncing";
  if (sync.status === "error") return "error";
  if (sync.conflicts.length > 0) return "syncedWithConflicts";
  if (!sync.syncEnabled) return "paused";
  if (!sync.lastSyncedAt) return "pending";
  return "synced";
}

export function formatSyncTime(
  iso: string | null,
  t: (key: TranslationKey, params?: TranslationParams) => string
): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - d.getTime()) / 1000));
  if (diffSec < 60) return t("account.justNow");
  if (diffSec < 3600) {
    return t("account.minutesAgo", { count: Math.floor(diffSec / 60) });
  }
  return `${String(d.getHours()).padStart(2, "0")}:${String(
    d.getMinutes()
  ).padStart(2, "0")}`;
}

/** 把 ISO 时间格式化为「2026-12-29 10:00」；解析失败时回退到原始字符串。 */
export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(
    d.getHours()
  )}:${pad(d.getMinutes())}`;
}

export function planLabel(
  planCode: string | undefined,
  status: string | undefined,
  isExpired: boolean,
  t: (key: TranslationKey, params?: TranslationParams) => string
): string {
  if (isExpired || status === "expired") return t("account.plan.expired");
  if (status === "canceled") return t("account.plan.canceled");
  if (status === "trial") return t("account.plan.trial");
  if (status === "past_due") return t("account.plan.pastDue");
  switch (planCode) {
    case "pro_monthly":
      return t("account.plan.monthly");
    case "pro_quarterly":
      return t("account.plan.quarterly");
    case "pro_yearly":
    case "pro_yearly_earlybird":
      return t("account.plan.yearly");
    default:
      return "Pro";
  }
}

export function shouldStackAccountMeta(
  emailWidth: number,
  sepWidth: number,
  expiryWidth: number,
  containerWidth: number
): boolean {
  if (containerWidth <= 0 || emailWidth <= 0 || expiryWidth <= 0) return false;
  return emailWidth + sepWidth + expiryWidth > containerWidth;
}
