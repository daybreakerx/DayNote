import {
  AlertTriangle,
  Cloud,
  ExternalLink,
  RefreshCw,
  ShieldAlert,
  X,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { noteBridge, syncBridge } from "../lib/bridge";
import { useI18n, type TranslationKey, type TranslationParams } from "../lib/i18n";
import {
  dismissSubscriptionNotice,
  evaluateSubscriptionNotice,
  isSubscriptionNoticeDismissed,
} from "../lib/subscriptionNotice";
import { useDelayedSyncing } from "../lib/syncHelpers";
import type { CloudRegion, SyncSnapshot } from "../types/sync";
import { Tooltip } from "./Tooltip";

const THEME = {
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";
const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: THEME.border,
} as const;

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60 whitespace-nowrap shrink-0";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50 whitespace-nowrap shrink-0";

const GHOST_BUTTON_CLASS =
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

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 MB";
  const gb = 1024 * 1024 * 1024;
  const mb = 1024 * 1024;
  if (bytes >= gb) {
    return `${(bytes / gb).toFixed(bytes % gb === 0 ? 0 : 1)} GB`;
  }
  return `${Math.max(1, Math.round(bytes / mb))} MB`;
}

function formatDateOnly(iso: string | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
}

function formatSyncTime(
  iso: string | null,
  t: (key: TranslationKey, params?: TranslationParams) => string
): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - d.getTime()) / 1000));
  if (diffSec < 60) return t("account.justNow");
  if (diffSec < 3600) return t("account.minutesAgo", { count: Math.floor(diffSec / 60) });
  return `${String(d.getHours()).padStart(2, "0")}:${String(
    d.getMinutes()
  ).padStart(2, "0")}`;
}

/** 把 ISO 时间格式化为「2026-12-29 10:00」；解析失败时回退到原始字符串。 */
function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(
    d.getHours()
  )}:${pad(d.getMinutes())}`;
}

function planLabel(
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

function AccountMetaSubtitle({
  emailText,
  expiryText,
}: {
  emailText: string;
  expiryText: string;
}) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const emailRef = useRef<HTMLSpanElement | null>(null);
  const sepRef = useRef<HTMLSpanElement | null>(null);
  const expiryRef = useRef<HTMLSpanElement | null>(null);
  const [stacked, setStacked] = useState(false);

  const hasBoth = Boolean(emailText && expiryText);

  useLayoutEffect(() => {
    if (!hasBoth) {
      setStacked(false);
      return;
    }
    const measure = () => {
      const container = containerRef.current;
      if (!container) return;
      const containerWidth = container.getBoundingClientRect().width;
      const emailWidth = emailRef.current?.getBoundingClientRect().width ?? 0;
      const sepWidth = sepRef.current?.getBoundingClientRect().width ?? 0;
      const expiryWidth = expiryRef.current?.getBoundingClientRect().width ?? 0;
      setStacked(
        shouldStackAccountMeta(emailWidth, sepWidth, expiryWidth, containerWidth)
      );
    };
    measure();
    if (typeof ResizeObserver === "undefined" || !containerRef.current) return;
    const ro = new ResizeObserver(measure);
    ro.observe(containerRef.current);
    return () => ro.disconnect();
  }, [hasBoth, emailText, expiryText]);

  if (!emailText && !expiryText) return null;

  if (!hasBoth) {
    return (
      <div
        className={`mt-0.5 text-[11px] leading-snug ${
          emailText ? "break-all" : "break-words"
        }`}
        style={{ color: THEME.muted }}
      >
        {emailText || expiryText}
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      className="relative mt-0.5 text-[11px] leading-snug"
      style={{ color: THEME.muted }}
    >
      <span
        ref={emailRef}
        aria-hidden="true"
        className="pointer-events-none invisible absolute left-0 top-0 whitespace-nowrap"
      >
        {emailText}
      </span>
      <span
        ref={sepRef}
        aria-hidden="true"
        className="pointer-events-none invisible absolute left-0 top-0 whitespace-pre"
      >
        {" · "}
      </span>
      <span
        ref={expiryRef}
        aria-hidden="true"
        className="pointer-events-none invisible absolute left-0 top-0 whitespace-nowrap"
      >
        {expiryText}
      </span>
      {stacked ? (
        <>
          <div className="break-all">{emailText}</div>
          <div className="break-words">{expiryText}</div>
        </>
      ) : (
        <div className="whitespace-nowrap">
          <span className="whitespace-nowrap">{emailText}</span>
          <span className="whitespace-pre">{" · "}</span>
          <span className="whitespace-nowrap">{expiryText}</span>
        </div>
      )}
    </div>
  );
}

interface AccountSettingsPanelProps {
  sync: SyncSnapshot | null;
  onSyncChange: (next: SyncSnapshot) => void;
  onNavigateGeneral: () => void;
}

export function AccountSettingsPanel({
  sync,
  onSyncChange,
  onNavigateGeneral,
}: AccountSettingsPanelProps) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [avatarFailed, setAvatarFailed] = useState(false);
  const [dismissedNoticeKeys, setDismissedNoticeKeys] = useState<Record<string, boolean>>({});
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

  // 头像地址是 6 小时有效期的签名 URL，重新拉取后可能变化：
  // 地址一变就重置失败标记，让新地址有机会重新加载。
  const avatarUrl = sync?.avatarUrl ?? null;
  useEffect(() => {
    setAvatarFailed(false);
  }, [avatarUrl]);

  if (!sync) {
    return (
      <div
        className="flex h-40 items-center justify-center text-xs"
        style={{ color: THEME.muted }}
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
    const authorizing = sync.status === "authorizing";
    const authExpired = sync.status === "auth_expired";
    const selectRegion = (region: CloudRegion) => {
      if (authorizing || busy || sync.region === region) return;
      void runAction(() => syncBridge.setRegion(region));
    };

    return (
      <div>
        <div className={GROUP_TITLE_CLASS}>{t("account.groupTitle")}</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div className="flex flex-col gap-3 p-3.5">
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="text-[13px] font-semibold">
                  {authExpired
                    ? t("note.syncAlert.authExpiredTitle")
                    : t("account.offlineTitle")}
                </div>
                <p
                  className="mt-1 text-[11.5px] leading-relaxed"
                  style={{ color: THEME.muted }}
                >
                  {authExpired
                    ? t("note.syncAlert.authExpiredDesc")
                    : t("account.offlineDesc")}
                </p>
              </div>
              <span
                className={`shrink-0 rounded-full px-2 py-0.5 text-[10.5px] font-semibold ${
                  authExpired
                    ? "bg-red-500/12 text-red-600"
                    : "bg-[#503E14]/[0.08] text-[#7A725A]"
                }`}
              >
                {authExpired
                  ? t("note.syncAlert.reSignIn")
                  : t("account.offlineBadge")}
              </span>
            </div>

            <div className="h-px" style={{ backgroundColor: THEME.border }} />

            <div>
              <div className="mb-1.5 text-[12px] font-semibold">
                {t("account.regionLabel")}
              </div>
              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  disabled={authorizing || busy}
                  onClick={() => selectRegion("cn")}
                  className={`flex flex-col gap-0.5 rounded-[9px] border px-2.5 py-2 text-left transition ${
                    sync.region === "cn"
                      ? "border-[#E8844E] bg-[#FFFDF2] shadow-[0_0_0_2px_rgba(232,132,78,0.15)]"
                      : "border-[#E7DDB0] bg-white/45 hover:bg-white/70"
                  }`}
                >
                  <span className="text-[12px] font-semibold">
                    {t("account.regionCn")}
                  </span>
                  <span
                    className="truncate font-mono text-[10.5px]"
                    style={{ color: THEME.muted }}
                  >
                    {sync.region === "cn"
                      ? sync.cloudOrigin.replace(/^https?:\/\//, "")
                      : "note.daybreaker.cn"}
                  </span>
                </button>
                <button
                  type="button"
                  disabled={authorizing || busy}
                  onClick={() => selectRegion("global")}
                  className={`flex flex-col gap-0.5 rounded-[9px] border px-2.5 py-2 text-left transition ${
                    sync.region === "global"
                      ? "border-[#E8844E] bg-[#FFFDF2] shadow-[0_0_0_2px_rgba(232,132,78,0.15)]"
                      : "border-[#E7DDB0] bg-white/45 hover:bg-white/70"
                  }`}
                >
                  <span className="text-[12px] font-semibold">
                    {t("account.regionGlobal")}
                  </span>
                  <span
                    className="truncate font-mono text-[10.5px]"
                    style={{ color: THEME.muted }}
                  >
                    {sync.region === "global"
                      ? sync.cloudOrigin.replace(/^https?:\/\//, "")
                      : "note-global.daybreaker.cn"}
                  </span>
                </button>
              </div>
              <p
                className="mt-1.5 text-[11px] leading-relaxed"
                style={{ color: THEME.muted }}
              >
                {t("account.regionHint")}
              </p>
            </div>

            {authorizing ? (
              <div
                className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-[11.5px]"
                style={{
                  backgroundColor: "rgba(232, 132, 78, 0.10)",
                  borderColor: "rgba(232, 132, 78, 0.30)",
                  color: "#8A4A24",
                }}
              >
                <span className="flex items-center gap-2">
                  <RefreshCw className="h-3.5 w-3.5 shrink-0 animate-spin" />
                  <span>{t("account.waitingBrowser")}</span>
                </span>
                <button
                  type="button"
                  className={GHOST_BUTTON_CLASS}
                  onClick={() => void runAction(() => syncBridge.cancelLogin())}
                >
                  {t("common.cancel")}
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap items-center gap-2.5 pt-0.5">
                <button
                  type="button"
                  className={PRIMARY_BUTTON_CLASS}
                  disabled={busy}
                  onClick={() => void runAction(() => syncBridge.startLogin())}
                >
                  <Cloud className="h-3.5 w-3.5" />
                  <span>{t("account.signIn")}</span>
                </button>
                <span className="text-[11px]" style={{ color: THEME.faint }}>
                  {t("account.pkceHint")}
                </span>
              </div>
            )}

            {(actionError || sync.lastError) && (
              <div
                className="rounded-lg border px-2.5 py-1.5 text-[11px]"
                style={{
                  backgroundColor: "rgba(220, 38, 38, 0.07)",
                  borderColor: "rgba(220, 38, 38, 0.25)",
                  color: "#B91C1C",
                }}
              >
                {actionError || sync.lastError}
              </div>
            )}
          </div>
        </section>

        <div className={GROUP_TITLE_CLASS}>{t("account.syncGroupTitle")}</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div
            className="p-3.5 text-[11.5px] leading-relaxed"
            style={{ color: THEME.muted }}
          >
            {t("account.syncOfflineDesc")}
          </div>
        </section>
      </div>
    );
  }

  const isExpired =
    sync.status === "expired_readonly" ||
    (sync.subscription !== null && !sync.subscription.writable);
  const isSyncing = sync.status === "syncing";
  const showPreflight =
    sync.preflight.hasWarnings && !sync.preflightDismissed;
  const initialLetter = (sync.displayName || sync.email || "D")
    .trim()
    .charAt(0)
    .toUpperCase();
  const showAvatar = Boolean(sync.avatarUrl) && !avatarFailed;
  // 是否处于注销冷静期：以后端独立标记为准。
  // 不能只看「有没有计划清除时间」——云端返回 ACCOUNT_DELETION_PENDING 时
  // deletionScheduledAt 是可选的，缺少时间不代表不在冷静期。
  const isDeletionPending =
    sync.deletionPending || sync.status === "deletion_pending";
  const deletionScheduledLabel = formatDateTime(sync.deletionScheduledAt);
  const trimmedDisplayName = sync.displayName?.trim() ?? "";
  const trimmedEmail = sync.email?.trim() ?? "";
  const accountTitle =
    trimmedDisplayName || trimmedEmail || sync.accountId || t("account.defaultName");
  const subtitleEmail =
    trimmedDisplayName && trimmedEmail && trimmedDisplayName !== trimmedEmail
      ? trimmedEmail
      : "";
  const subtitleExpiry = sync.subscription?.currentPeriodEnd
    ? isExpired
      ? t("account.expiredAt", {
          date: formatDateOnly(sync.subscription.currentPeriodEnd),
        })
      : t("account.validUntil", {
          date: formatDateOnly(sync.subscription.currentPeriodEnd),
        })
    : "";

  const noteCount = sync.quota?.noteCount ?? 0;
  const noteQuota = sync.quota?.noteQuotaCount ?? sync.subscription?.noteQuotaCount ?? 2000;
  const storageUsed = sync.quota?.storageUsedBytes ?? 0;
  const storageQuota =
    sync.quota?.storageQuotaBytes ?? sync.subscription?.storageQuotaBytes ?? 1024 * 1024 * 1024;
  const notePct = noteQuota > 0 ? Math.min(100, Math.round((noteCount / noteQuota) * 100)) : 0;
  const storagePct =
    storageQuota > 0 ? Math.min(100, Math.round((storageUsed / storageQuota) * 100)) : 0;

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("account.accountAndSub")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          {isDeletionPending && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.08)",
                borderColor: "rgba(220, 38, 38, 0.32)",
                color: "#991B1B",
              }}
            >
              <div className="flex items-start gap-1.5">
                <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                <div>
                  <strong>{t("account.deletionTitle")}</strong>{" "}
                  {t("account.deletionDesc")}
                  {deletionScheduledLabel && (
                    <>
                      {" "}
                      {t("account.deletionScheduled")}<strong>{deletionScheduledLabel}</strong>
                    </>
                  )}{" "}
                  {t("account.deletionPermanent")}
                </div>
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => handleOpenExternal("/?tab=account")}
                >
                  <span>{t("account.cancelDeletionWeb")}</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => handleOpenExternal("/?tab=account")}
                >
                  <span>{t("account.exportData")}</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-6 px-2 text-[11px]`}
                  disabled={busy || isSyncing}
                  onClick={() => void runAction(() => syncBridge.syncNow())}
                >
                  {t("account.recheckAfterCancel")}
                </button>
              </div>
            </div>
          )}

          <div className="flex items-center gap-3">
            {showAvatar ? (
              <img
                src={sync.avatarUrl ?? undefined}
                alt=""
                className="h-9 w-9 shrink-0 rounded-full object-cover shadow-sm"
                onError={() => setAvatarFailed(true)}
              />
            ) : (
              <div className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-gradient-to-br from-[#FFA866] to-[#E57E46] text-[15px] font-bold text-white shadow-sm">
                {initialLetter}
              </div>
            )}
            <div className="min-w-0 flex-1">
              <div className="flex min-w-0 flex-nowrap items-center gap-1.5">
                <span className="min-w-0 truncate text-[13px] font-semibold">
                  {accountTitle}
                </span>
                <span
                  className={`shrink-0 whitespace-nowrap rounded-full px-2 py-0.5 text-[10.5px] font-semibold ${
                    isExpired
                      ? "bg-[#503E14]/[0.08] text-[#7A725A]"
                      : sync.subscription?.status === "canceled"
                        ? "bg-[#E8844E]/15 text-[#9A4A1C]"
                        : "bg-emerald-600/10 text-emerald-700"
                  }`}
                >
                  {planLabel(sync.subscription?.planCode, sync.subscription?.status, isExpired, t)}
                </span>
              </div>
              <AccountMetaSubtitle
                emailText={subtitleEmail}
                expiryText={subtitleExpiry}
              />
            </div>
            <Tooltip content={t("account.manageTooltip")} align="end">
              <button
                type="button"
                className={SECONDARY_BUTTON_CLASS}
                onClick={() => handleOpenExternal("/?tab=account")}
              >
                <span>{t("account.manage")}</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </Tooltip>
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              onClick={() => handleOpenExternal("/")}
            >
              <span>{t("account.web")}</span>
              <ExternalLink className="h-3 w-3" />
            </button>
            <button
              type="button"
              disabled={busy}
              className={`${GHOST_BUTTON_CLASS} hover:!bg-red-500/10 hover:!text-red-600`}
              onClick={() => void runAction(() => syncBridge.logout())}
            >
              {t("account.signOut")}
            </button>
          </div>

          {showSubscriptionNotice && subscriptionNotice && (
            <div
              className="rounded-lg border px-3 py-2.5 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "#FFFDF2",
                borderColor: THEME.border,
                color: "#574C34",
              }}
            >
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="font-semibold text-[#23201A]">
                    {subscriptionNotice.kind === "trial_ending"
                      ? t("account.notice.trialTitle", { days: subscriptionNotice.daysLeft })
                      : subscriptionNotice.kind === "pass_ending"
                        ? t("account.notice.passTitle", { days: subscriptionNotice.daysLeft })
                        : subscriptionNotice.kind === "canceled"
                          ? t("account.notice.canceledTitle")
                          : t("account.notice.expiredTitle")}
                  </div>
                  <p className="mt-0.5 text-[11px] leading-relaxed" style={{ color: THEME.muted }}>
                    {subscriptionNotice.kind === "trial_ending"
                      ? t("account.notice.trialDesc")
                      : subscriptionNotice.kind === "pass_ending"
                        ? t("account.notice.passDesc")
                        : subscriptionNotice.kind === "canceled"
                          ? t("account.notice.canceledDesc", {
                              date: subscriptionNotice.periodEndDate,
                            })
                          : t("account.notice.expiredDesc")}
                  </p>
                </div>
                <button
                  type="button"
                  aria-label={t("account.dismissNotice")}
                  className="grid h-5 w-5 shrink-0 place-items-center rounded text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
                  onClick={handleDismissSubscriptionNotice}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => handleOpenExternal("/?tab=billing")}
                >
                  <span>
                    {subscriptionNotice.kind === "trial_ending"
                      ? t("account.notice.viewPlans")
                      : subscriptionNotice.kind === "pass_ending"
                        ? t("account.notice.renewNow")
                        : t("account.notice.viewBilling")}
                  </span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                {subscriptionNotice.kind === "expired" && (
                  <button
                    type="button"
                    className={`${GHOST_BUTTON_CLASS} h-6 px-2 text-[11px]`}
                    disabled={busy || isSyncing}
                    onClick={() => void runAction(() => syncBridge.syncNow())}
                  >
                    <RefreshCw
                      className={`h-3 w-3 ${showSyncSpinner ? "animate-spin" : ""}`}
                    />
                    <span>
                      {isSyncing
                        ? t("account.syncingBtn")
                        : t("account.refreshEntitlementBtn")}
                    </span>
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      </section>

      <div className={GROUP_TITLE_CLASS}>{t("account.syncGroupTitle")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-[13px] font-semibold">{t("account.autoSync")}</span>
                {(() => {
                  const badge = resolveAutoSyncBadge(sync, {
                    isDeletionPending,
                    isExpired,
                    showSyncSpinner,
                  });
                  switch (badge) {
                    case "pausedDeletion":
                      return (
                        <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                          {t("account.status.pausedDeletion")}
                        </span>
                      );
                    case "pausedOffline":
                      return (
                        <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                          {t("account.status.pausedOffline")}
                        </span>
                      );
                    case "syncing":
                      return (
                        <span className="inline-flex items-center gap-1 rounded-full bg-[#E8844E]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#9A4A1C]">
                          <RefreshCw className="h-2.5 w-2.5 animate-spin" />
                          {t("account.status.syncing")}
                        </span>
                      );
                    case "error":
                      return (
                        <span className="rounded-full bg-red-500/12 px-2 py-0.5 text-[10.5px] font-semibold text-red-600">
                          {t("account.status.error")}
                        </span>
                      );
                    case "syncedWithConflicts":
                      return (
                        <span className="rounded-full bg-[#E8844E]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#9A4A1C]">
                          {t("account.status.syncedWithConflicts", { count: sync.conflicts.length })}
                        </span>
                      );
                    case "paused":
                      return (
                        <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                          {t("account.status.paused")}
                        </span>
                      );
                    case "pending":
                      return (
                        <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                          {t("account.status.pending")}
                        </span>
                      );
                    case "synced":
                      return (
                        <span className="rounded-full bg-emerald-600/10 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-700">
                          {t("account.status.synced")} · {formatSyncTime(sync.lastSyncedAt, t)}
                        </span>
                      );
                  }
                })()}
              </div>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: THEME.muted }}
              >
                {t("account.syncScopeDesc")}
              </div>
            </div>

            <div className="flex shrink-0 items-center gap-2">
              <button
                type="button"
                className={SECONDARY_BUTTON_CLASS}
                disabled={busy || isSyncing || (!isExpired && !isDeletionPending && !sync.syncEnabled)}
                onClick={() => void runAction(() => syncBridge.syncNow())}
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${showSyncSpinner ? "animate-spin" : ""}`}
                />
                <span>
                  {isSyncing
                    ? t("account.syncingBtn")
                    : isDeletionPending
                      ? t("account.recheckBtn")
                      : isExpired
                        ? t("account.refreshEntitlementBtn")
                        : t("account.syncNowBtn")}
                </span>
              </button>
              <button
                type="button"
                role="switch"
                aria-checked={
                  sync.syncEnabled && !isExpired && !isDeletionPending
                }
                aria-label={t("account.autoSync")}
                disabled={busy || isExpired || isDeletionPending}
                onClick={() =>
                  void runAction(() =>
                    syncBridge.setSyncEnabled(!sync.syncEnabled)
                  )
                }
                className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
                style={{
                  backgroundColor:
                    sync.syncEnabled && !isExpired && !isDeletionPending
                      ? THEME.accent
                      : "rgba(80, 62, 20, 0.16)",
                }}
              >
                <span
                  className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                  style={{
                    transform:
                      sync.syncEnabled && !isExpired && !isDeletionPending
                        ? "translateX(16px)"
                        : "translateX(2px)",
                  }}
                />
              </button>
            </div>
          </div>

          {showPreflight && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              <div className="flex items-start justify-between gap-2">
                <span className="flex items-center gap-1.5 font-semibold">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                  <span>{t("account.preflightTitle")}</span>
                </span>
                <button
                  type="button"
                  aria-label={t("account.dismissNotice")}
                  className="grid h-5 w-5 shrink-0 place-items-center rounded hover:bg-black/10"
                  onClick={() =>
                    void runAction(() => syncBridge.dismissPreflight())
                  }
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
              <ul className="mt-1 list-disc pl-4 text-[11px] leading-relaxed">
                {sync.preflight.warnings.map((w) => (
                  <li key={w}>{w}</li>
                ))}
              </ul>
              <div className="mt-2 flex items-center gap-2">
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={onNavigateGeneral}
                >
                  {t("account.goToGeneral")}
                </button>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-6 px-2 text-[11px]`}
                  onClick={() =>
                    void runAction(() => syncBridge.dismissPreflight())
                  }
                >
                  {t("common.gotIt")}
                </button>
              </div>
            </div>
          )}

          {sync.conflicts.length > 0 && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px]"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 font-semibold">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {t("account.conflictsSummary", { count: sync.conflicts.length })}
                  </span>
                </span>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-5 px-1.5 text-[11px]`}
                  onClick={() =>
                    void runAction(() => syncBridge.dismissConflicts())
                  }
                >
                  {t("common.gotIt")}
                </button>
              </div>
              <div className="mt-1 space-y-0.5 font-mono text-[11px]">
                {sync.conflicts.slice(0, 5).map((item) => (
                  <div key={item.id} className="truncate">
                    • {item.conflictFileName}
                  </div>
                ))}
              </div>
            </div>
          )}

          {sync.warnings && sync.warnings.length > 0 && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px]"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 font-semibold">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {t("account.warningsSummary", { count: sync.warnings.length })}
                  </span>
                </span>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-5 px-1.5 text-[11px]`}
                  onClick={() =>
                    void runAction(() => syncBridge.dismissWarnings())
                  }
                >
                  {t("common.gotIt")}
                </button>
              </div>
              <div className="mt-1 space-y-1 text-[11px]">
                {sync.warnings.slice(0, 5).map((item) => (
                  <div key={item.id} className="leading-snug">
                    <span className="font-mono font-medium">{item.title}</span>
                    <span className="opacity-85"> — {item.reason}</span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {(actionError || sync.lastError) && (
            <div
              className="rounded-lg border px-2.5 py-1.5 text-[11px]"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.07)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {actionError || sync.lastError}
            </div>
          )}

          <div className="h-px" style={{ backgroundColor: THEME.border }} />

          <div className="grid grid-cols-2 gap-3.5">
            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between text-[11.5px]">
                <span style={{ color: THEME.muted }}>{t("account.quotaNotes")}</span>
                <span className="font-semibold tabular-nums">
                  {t("account.quotaNotesValue", { used: noteCount, total: noteQuota })}
                </span>
              </div>
              <div className="h-1.5 overflow-hidden rounded-full bg-[#503E14]/10">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-[#EE9260] to-[#E8844E] transition-all"
                  style={{ width: `${Math.max(noteCount > 0 ? 4 : 0, notePct)}%` }}
                />
              </div>
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between text-[11.5px]">
                <span style={{ color: THEME.muted }}>{t("account.quotaAssets")}</span>
                <span className="font-semibold tabular-nums">
                  {formatBytes(storageUsed)} / {formatBytes(storageQuota)}
                </span>
              </div>
              <div className="h-1.5 overflow-hidden rounded-full bg-[#503E14]/10">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-[#EE9260] to-[#E8844E] transition-all"
                  style={{
                    width: `${Math.max(storageUsed > 0 ? 4 : 0, storagePct)}%`,
                  }}
                />
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}
