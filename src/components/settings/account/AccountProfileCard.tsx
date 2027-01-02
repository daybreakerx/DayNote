import { ExternalLink, RefreshCw, ShieldAlert, X } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { syncBridge } from "../../../lib/bridge";
import { useI18n } from "../../../lib/i18n";
import type { SubscriptionNoticeState } from "../../../lib/subscriptionNotice";
import type { SyncSnapshot } from "../../../types/sync";
import { Tooltip } from "../../ui/Tooltip";
import {
  ACCOUNT_THEME,
  formatDateOnly,
  formatDateTime,
  GHOST_BUTTON_CLASS,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS,
  planLabel,
  SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
  shouldStackAccountMeta,
} from "./accountHelpers";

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
        style={{ color: ACCOUNT_THEME.muted }}
      >
        {emailText || expiryText}
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      className="relative mt-0.5 text-[11px] leading-snug"
      style={{ color: ACCOUNT_THEME.muted }}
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

interface AccountProfileCardProps {
  sync: SyncSnapshot;
  busy: boolean;
  isExpired: boolean;
  isSyncing: boolean;
  isDeletionPending: boolean;
  showSyncSpinner: boolean;
  subscriptionNotice: SubscriptionNoticeState | null;
  showSubscriptionNotice: boolean;
  onDismissSubscriptionNotice: () => void;
  onOpenExternal: (path: string) => void;
  runAction: (fn: () => Promise<SyncSnapshot>) => Promise<void>;
}

export function AccountProfileCard({
  sync,
  busy,
  isExpired,
  isSyncing,
  isDeletionPending,
  showSyncSpinner,
  subscriptionNotice,
  showSubscriptionNotice,
  onDismissSubscriptionNotice,
  onOpenExternal,
  runAction,
}: AccountProfileCardProps) {
  const { t } = useI18n();
  const [avatarFailed, setAvatarFailed] = useState(false);
  const avatarSrc = sync.avatarDataUrl || sync.avatarUrl || null;
  const isInlineDataAvatar = Boolean(avatarSrc?.startsWith("data:"));
  const [avatarLoaded, setAvatarLoaded] = useState(isInlineDataAvatar);
  const avatarImgRef = useRef<HTMLImageElement | null>(null);

  // Prefer local cached data URL (0ms decode) and fall back to remote signed URL.
  // Keep data: URIs immediately visible to avoid flashing back to initial letter on background refresh.
  useLayoutEffect(() => {
    setAvatarFailed(false);
    if (!avatarSrc) {
      setAvatarLoaded(false);
      return;
    }
    if (isInlineDataAvatar) {
      setAvatarLoaded(true);
      return;
    }
    const img = avatarImgRef.current;
    if (img?.complete && img.naturalWidth > 0) {
      setAvatarLoaded(true);
    } else {
      setAvatarLoaded(false);
    }
  }, [avatarSrc, isInlineDataAvatar]);

  const initialLetter = (sync.displayName || sync.email || "D")
    .trim()
    .charAt(0)
    .toUpperCase();
  const showAvatar = Boolean(avatarSrc) && !avatarFailed;
  const deletionScheduledLabel = formatDateTime(sync.deletionScheduledAt);
  const trimmedDisplayName = sync.displayName?.trim() ?? "";
  const trimmedEmail = sync.email?.trim() ?? "";
  const accountTitle =
    trimmedDisplayName ||
    trimmedEmail ||
    sync.accountId ||
    t("account.defaultName");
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

  return (
    <>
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
                      {t("account.deletionScheduled")}
                      <strong>{deletionScheduledLabel}</strong>
                    </>
                  )}{" "}
                  {t("account.deletionPermanent")}
                </div>
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => onOpenExternal("/?tab=account")}
                >
                  <span>{t("account.cancelDeletionWeb")}</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => onOpenExternal("/?tab=account")}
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
            <div className="relative h-9 w-9 shrink-0 overflow-hidden rounded-full shadow-sm">
              <div
                aria-hidden={showAvatar && avatarLoaded}
                className="grid h-full w-full place-items-center bg-gradient-to-br from-[#FFA866] to-[#E57E46] text-[15px] font-bold text-white"
              >
                {initialLetter}
              </div>
              {showAvatar && (
                <img
                  ref={avatarImgRef}
                  src={avatarSrc ?? undefined}
                  alt=""
                  className={`absolute inset-0 h-full w-full object-cover transition-opacity duration-200 ${
                    avatarLoaded || isInlineDataAvatar
                      ? "opacity-100"
                      : "opacity-0"
                  }`}
                  onLoad={() => setAvatarLoaded(true)}
                  onError={() => setAvatarFailed(true)}
                />
              )}
            </div>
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
                  {planLabel(
                    sync.subscription?.planCode,
                    sync.subscription?.status,
                    isExpired,
                    t
                  )}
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
                onClick={() => onOpenExternal("/?tab=account")}
              >
                <span>{t("account.manage")}</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </Tooltip>
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              onClick={() => onOpenExternal("/")}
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
              className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "#FFFDF2",
                borderColor: ACCOUNT_THEME.border,
                color: "#574C34",
              }}
            >
              <div className="min-w-0 flex-1">
                <div className="font-semibold text-[#23201A]">
                  {subscriptionNotice.kind === "trial_ending"
                    ? t("account.notice.trialTitle", {
                        days: subscriptionNotice.daysLeft,
                      })
                    : subscriptionNotice.kind === "pass_ending"
                      ? t("account.notice.passTitle", {
                          days: subscriptionNotice.daysLeft,
                        })
                      : subscriptionNotice.kind === "canceled"
                        ? t("account.notice.canceledTitle")
                        : t("account.notice.expiredTitle")}
                </div>
                <p
                  className="mt-0.5 text-[11px] leading-relaxed"
                  style={{ color: ACCOUNT_THEME.muted }}
                >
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
              <div className="flex shrink-0 items-center gap-1.5">
                {subscriptionNotice.kind === "expired" && (
                  <button
                    type="button"
                    className={`${GHOST_BUTTON_CLASS} h-7 px-2 text-[11px]`}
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
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-7 px-2.5 text-[11px]`}
                  onClick={() => onOpenExternal("/?tab=billing")}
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
                <button
                  type="button"
                  aria-label={t("account.dismissNotice")}
                  className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
                  onClick={onDismissSubscriptionNotice}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          )}
        </div>
      </section>
    </>
  );
}
