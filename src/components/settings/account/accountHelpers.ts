import type { TranslationKey, TranslationParams } from "../../../lib/i18n";
import type { SyncSnapshot } from "../../../types/sync";

export const ACCOUNT_THEME = {
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

export const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

export const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";
export const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: ACCOUNT_THEME.border,
} as const;

export const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60 whitespace-nowrap shrink-0";

export const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50 whitespace-nowrap shrink-0";

export const GHOST_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg px-2.5 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-45 whitespace-nowrap shrink-0";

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

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 MB";
  const gb = 1024 * 1024 * 1024;
  const mb = 1024 * 1024;
  if (bytes >= gb) {
    return `${(bytes / gb).toFixed(bytes % gb === 0 ? 0 : 1)} GB`;
  }
  return `${Math.max(1, Math.round(bytes / mb))} MB`;
}

export function formatDateOnly(iso: string | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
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
