import {
  Check,
  ChevronDown,
  ChevronUp,
  Clock,
  Crown,
  ExternalLink,
  Gift,
  QrCode,
  RefreshCw,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  computeEarlyBirdCountdown,
  formatMinorAmount,
  formatMonthlyEquivalent,
  mergeDesktopPlans,
  resolveBillingViewMode,
  type DesktopPlanOption,
} from "../lib/billingHelpers";
import { noteBridge, syncBridge } from "../lib/bridge";
import { useI18n, type TranslationKey } from "../lib/i18n";
import type {
  AlipayWebPayCheckoutInfo,
  BillingCatalogResponse,
  BillingPlansResponse,
  NowPayCheckoutInfo,
  SubscriptionSummary,
  SyncSnapshot,
} from "../types/sync";
import { DesktopAlipayWebPayModal } from "./DesktopAlipayWebPayModal";
import { DesktopNowPayModal } from "./DesktopNowPayModal";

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
  "inline-flex h-8 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3.5 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60 whitespace-nowrap shrink-0";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50 whitespace-nowrap shrink-0";

function formatBytesCompact(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "1 GB";
  const gb = 1024 * 1024 * 1024;
  if (bytes >= gb) {
    return `${(bytes / gb).toFixed(bytes % gb === 0 ? 0 : 1)} GB`;
  }
  return `${Math.max(1, Math.round(bytes / (1024 * 1024)))} MB`;
}

function formatDateOnly(iso: string | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
}

function planNameKey(code: string): TranslationKey {
  switch (code) {
    case "pro_monthly":
      return "account.billing.planMonthly";
    case "pro_quarterly":
      return "account.billing.planQuarterly";
    case "pro_yearly_earlybird":
      return "account.billing.planYearlyEarly";
    default:
      return "account.billing.planYearly";
  }
}

interface DesktopBillingSectionProps {
  sync: SyncSnapshot;
  onSyncChange: (next: SyncSnapshot) => void;
}

export function DesktopBillingSection({
  sync,
  onSyncChange,
}: DesktopBillingSectionProps) {
  const { t } = useI18n();
  const [catalog, setCatalog] = useState<BillingCatalogResponse | null>(null);
  const [plansRes, setPlansRes] = useState<BillingPlansResponse | null>(null);
  const [selectedCode, setSelectedCode] = useState<string>("");
  const [checkoutBusy, setCheckoutBusy] = useState(false);
  const [portalBusy, setPortalBusy] = useState(false);
  const [creemPending, setCreemPending] = useState(false);
  const [pendingNowPay, setPendingNowPay] =
    useState<NowPayCheckoutInfo | null>(null);
  const [pendingAlipayWebPay, setPendingAlipayWebPay] =
    useState<AlipayWebPayCheckoutInfo | null>(null);
  const [renewOpen, setRenewOpen] = useState(false);

  const [redeemOpen, setRedeemOpen] = useState(false);
  const [redeemInput, setRedeemInput] = useState("");
  const [redeemBusy, setRedeemBusy] = useState(false);

  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const loadBillingData = useCallback(async () => {
    const [cat, plans] = await Promise.allSettled([
      syncBridge.getBillingCatalog(sync.region),
      syncBridge.getBillingPlans(),
    ]);
    if (cat.status === "fulfilled") {
      setCatalog(cat.value);
    }
    if (plans.status === "fulfilled") {
      setPlansRes(plans.value);
    }
  }, [sync.region]);

  useEffect(() => {
    let active = true;
    void (async () => {
      const [cat, plans] = await Promise.allSettled([
        syncBridge.getBillingCatalog(sync.region),
        syncBridge.getBillingPlans(),
      ]);
      if (!active) return;
      if (cat.status === "fulfilled") setCatalog(cat.value);
      if (plans.status === "fulfilled") setPlansRes(plans.value);
    })();
    return () => {
      active = false;
    };
  }, [sync.region, sync.accountId, sync.subscription?.status, sync.subscription?.currentPeriodEnd]);

  // Global Creem: silently refresh entitlement once when window regains focus after checkout
  useEffect(() => {
    if (!creemPending) return;
    let refreshing = false;
    const handleFocus = () => {
      if (refreshing) return;
      refreshing = true;
      void (async () => {
        try {
          const next = await syncBridge.syncNow();
          onSyncChange(next);
          await loadBillingData();
          if (resolveBillingViewMode(next) === "pro_active") {
            setCreemPending(false);
          }
        } catch {
          // ignore transient refresh failures on focus
        } finally {
          refreshing = false;
        }
      })();
    };
    window.addEventListener("focus", handleFocus);
    return () => window.removeEventListener("focus", handleFocus);
  }, [creemPending, loadBillingData, onSyncChange]);

  const viewMode = resolveBillingViewMode(sync);
  const plans = useMemo<DesktopPlanOption[]>(
    () => mergeDesktopPlans(catalog, plansRes, sync.region),
    [catalog, plansRes, sync.region]
  );

  useEffect(() => {
    if (plans.length === 0) return;
    if (selectedCode && plans.some((p) => p.code === selectedCode)) return;
    const preferred =
      plans.find((p) => p.recommended && p.available) ||
      plans.find((p) => p.earlyBird && p.available) ||
      plans.find((p) => p.available) ||
      plans[0];
    if (preferred) setSelectedCode(preferred.code);
  }, [plans, selectedCode]);

  const selectedPlan = useMemo(
    () => plans.find((p) => p.code === selectedCode) ?? plans[0] ?? null,
    [plans, selectedCode]
  );

  const countdown = useMemo(
    () => computeEarlyBirdCountdown(catalog?.earlyBirdEndsAt),
    [catalog?.earlyBirdEndsAt]
  );

  const handleOpenWebBilling = () => {
    const base = sync.cloudOrigin.replace(/\/+$/, "");
    void noteBridge.openExternalUrl(`${base}/?tab=billing`).catch(() => {});
  };

  const useAlipayWebPay =
    sync.region === "cn" && Boolean(plansRes?.alipayWebPayEnabled);

  const handleCheckout = async () => {
    if (!selectedPlan || checkoutBusy) return;
    setCheckoutBusy(true);
    setError(null);
    setNotice(null);
    try {
      if (sync.region === "cn") {
        if (useAlipayWebPay) {
          const res = await syncBridge.createAlipayWebPayCheckout(
            selectedPlan.code,
            "qr",
            220
          );
          setPendingAlipayWebPay(res.checkout);
        } else {
          const res = await syncBridge.createNowPayCheckout(
            selectedPlan.code,
            selectedPlan.skuId
          );
          setPendingNowPay(res.checkout);
        }
      } else {
        const res = await syncBridge.createCreemCheckout(selectedPlan.code);
        await noteBridge.openExternalUrl(res.checkout.checkoutUrl);
        setCreemPending(true);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckoutBusy(false);
    }
  };

  const handleAlipayWebPayActivated = async (
    _sub: SubscriptionSummary | null
  ) => {
    const wasActivePro = viewMode === "pro_active";
    setPendingAlipayWebPay(null);
    setRenewOpen(false);
    setNotice(
      wasActivePro
        ? t("account.billing.renewedNotice")
        : t("account.billing.nowpay.activated")
    );
    setError(null);
    try {
      const snap = await syncBridge.getSnapshot();
      onSyncChange(snap);
      await loadBillingData();
    } catch {
      // snapshot event will also propagate
    }
  };

  const handleNowPayActivated = async (_sub: SubscriptionSummary) => {
    setPendingNowPay(null);
    setNotice(t("account.billing.nowpay.activated"));
    setError(null);
    try {
      const snap = await syncBridge.getSnapshot();
      onSyncChange(snap);
      await loadBillingData();
    } catch {
      // snapshot event will also propagate
    }
  };

  const handleOpenCreemPortal = async () => {
    if (portalBusy) return;
    setPortalBusy(true);
    setError(null);
    try {
      const res = await syncBridge.createCreemPortal();
      await noteBridge.openExternalUrl(res.portalUrl);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPortalBusy(false);
    }
  };

  const handleRedeem = async () => {
    const trimmed = redeemInput.trim();
    if (!trimmed || redeemBusy) return;
    setRedeemBusy(true);
    setError(null);
    setNotice(null);
    try {
      await syncBridge.redeemCode(trimmed);
      setRedeemInput("");
      setRedeemOpen(false);
      setNotice(t("account.billing.redeemSuccess"));
      const snap = await syncBridge.getSnapshot();
      onSyncChange(snap);
      await loadBillingData();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRedeemBusy(false);
    }
  };

  const isCanceled = sync.subscription?.status === "canceled";
  const isTrial = sync.subscription?.status === "trial";
  const editionMismatch =
    Boolean(plansRes?.editionMismatch) ||
    plansRes?.blockedReason === "EDITION_MISMATCH";

  const canPurchase =
    !editionMismatch &&
    Boolean(selectedPlan?.available) &&
    (sync.region === "cn"
      ? useAlipayWebPay
        ? plansRes?.canPurchaseAlipayWebPay !== false
        : plansRes?.canPurchaseNowPay !== false
      : plansRes?.canPurchaseCreem !== false);

  const canStackRenewCn =
    sync.region === "cn" &&
    !editionMismatch &&
    useAlipayWebPay &&
    plansRes?.canPurchaseAlipayWebPay !== false &&
    plans.length > 0;

  const redeemBlock = (
    <div className="pt-1">
      <button
        type="button"
        onClick={() => setRedeemOpen((v) => !v)}
        className="inline-flex items-center gap-1.5 text-[11px] font-medium text-[#7A725A] transition hover:text-[#23201A]"
      >
        <Gift className="h-3.5 w-3.5 text-[#E8844E]" />
        <span>{t("account.billing.redeemToggle")}</span>
        {redeemOpen ? (
          <ChevronUp className="h-3 w-3" />
        ) : (
          <ChevronDown className="h-3 w-3" />
        )}
      </button>

      {redeemOpen && (
        <div className="mt-2 flex items-center gap-2">
          <input
            type="text"
            value={redeemInput}
            onChange={(e) => setRedeemInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void handleRedeem();
              }
            }}
            placeholder={t("account.billing.redeemPlaceholder")}
            className="h-7 min-w-0 flex-1 rounded-lg border border-[#E7DDB0] bg-white/75 px-2.5 font-mono text-xs text-[#23201A] outline-none placeholder:font-sans placeholder:text-[#A79E80] focus:border-[#E8844E] focus:bg-white"
          />
          <button
            type="button"
            disabled={redeemBusy || redeemInput.trim().length < 4}
            onClick={() => void handleRedeem()}
            className={SECONDARY_BUTTON_CLASS}
          >
            {redeemBusy
              ? t("account.billing.redeemBusy")
              : t("account.billing.redeemBtn")}
          </button>
        </div>
      )}
    </div>
  );

  if (viewMode === "pro_active") {
    const noteQuota =
      sync.subscription?.noteQuotaCount ?? catalog?.pro.noteQuotaCount ?? 2000;
    const storageQuota =
      sync.subscription?.storageQuotaBytes ??
      catalog?.pro.storageQuotaBytes ??
      1024 * 1024 * 1024;
    const showPortalBtn = Boolean(
      sync.region === "global" && plansRes?.canManageCreemPortal
    );

    return (
      <div id="desktop-billing-section">
        <div className={GROUP_TITLE_CLASS}>
          {t("account.billing.groupTitle")}
        </div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div className="flex flex-col gap-2.5 p-3.5">
            <div className="flex items-start justify-between gap-3">
              <div className="flex min-w-0 items-start gap-2.5">
                <span className="mt-0.5 grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-emerald-600/12 text-emerald-700">
                  <Crown className="h-4 w-4" />
                </span>
                <div className="min-w-0">
                  <div className="text-[13px] font-semibold">
                    {t("account.billing.proActiveTitle")}
                  </div>
                  <p
                    className="mt-0.5 text-[11.5px] leading-relaxed"
                    style={{ color: THEME.muted }}
                  >
                    {isCanceled && sync.subscription?.currentPeriodEnd
                      ? t("account.billing.proCanceledDesc", {
                          date: formatDateOnly(
                            sync.subscription.currentPeriodEnd
                          ),
                        })
                      : t("account.billing.proActiveDesc", {
                          notes: noteQuota,
                          storage: formatBytesCompact(storageQuota),
                        })}
                  </p>
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                {canStackRenewCn && (
                  <button
                    type="button"
                    onClick={() => {
                      setRenewOpen((v) => !v);
                      setError(null);
                    }}
                    className={
                      renewOpen
                        ? SECONDARY_BUTTON_CLASS
                        : "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-2.5 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 whitespace-nowrap shrink-0"
                    }
                  >
                    <QrCode className="h-3 w-3" />
                    <span>
                      {renewOpen
                        ? t("account.billing.renewCloseBtn")
                        : t("account.billing.renewBtn")}
                    </span>
                  </button>
                )}
                {showPortalBtn && (
                  <button
                    type="button"
                    disabled={portalBusy}
                    onClick={() => void handleOpenCreemPortal()}
                    className={SECONDARY_BUTTON_CLASS}
                  >
                    <span>{t("account.billing.managePortal")}</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                )}
                <button
                  type="button"
                  onClick={handleOpenWebBilling}
                  className={SECONDARY_BUTTON_CLASS}
                >
                  <span>{t("account.billing.viewOrdersWeb")}</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
              </div>
            </div>

            {canStackRenewCn && renewOpen && (
              <div className="flex flex-col gap-2.5 border-t border-[#E7DDB0]/80 pt-3">
                <div
                  className={`grid gap-2 ${
                    plans.length >= 3 ? "grid-cols-3" : "grid-cols-2"
                  }`}
                >
                  {plans.map((plan) => {
                    const isSelected = selectedPlan?.code === plan.code;
                    const monthlyEq = formatMonthlyEquivalent(
                      plan.amountMinor,
                      plan.durationDays,
                      plan.currency
                    );
                    return (
                      <button
                        key={plan.code}
                        type="button"
                        disabled={!plan.available}
                        onClick={() => {
                          setSelectedCode(plan.code);
                          setError(null);
                        }}
                        className={`relative flex flex-col justify-between rounded-xl border p-2.5 text-left transition ${
                          isSelected
                            ? "border-[#E8844E] bg-[#FFFDF2] shadow-[0_0_0_2px_rgba(232,132,78,0.16)]"
                            : "border-[#E7DDB0] bg-white/50 hover:bg-white/80"
                        } disabled:cursor-not-allowed disabled:opacity-50`}
                      >
                        <div className="flex items-center justify-between gap-1">
                          <span className="truncate text-[11.5px] font-semibold text-[#23201A]">
                            {t(planNameKey(plan.code))}
                          </span>
                          {(plan.earlyBird || plan.recommended) && (
                            <span className="shrink-0 rounded-full bg-[#E8844E]/15 px-1.5 py-0.5 text-[9.5px] font-semibold text-[#B4531E]">
                              {plan.earlyBird
                                ? t("account.billing.earlyBirdTag")
                                : t("account.billing.recommendedTag")}
                            </span>
                          )}
                        </div>

                        <div className="mt-2 flex items-baseline gap-1.5">
                          <span className="text-[18px] font-bold tracking-tight text-[#23201A] tabular-nums">
                            {formatMinorAmount(plan.amountMinor, plan.currency)}
                          </span>
                          {plan.originalAmountMinor &&
                            plan.originalAmountMinor > plan.amountMinor && (
                              <span
                                className="text-[11px] line-through tabular-nums"
                                style={{ color: THEME.faint }}
                              >
                                {formatMinorAmount(
                                  plan.originalAmountMinor,
                                  plan.currency
                                )}
                              </span>
                            )}
                        </div>

                        <div
                          className="mt-1 text-[10.5px]"
                          style={{ color: THEME.muted }}
                        >
                          {monthlyEq
                            ? t("account.billing.perMonthHint", {
                                price: monthlyEq,
                              })
                            : t("account.billing.durationDays", {
                                days: plan.durationDays,
                              })}
                        </div>
                      </button>
                    );
                  })}
                </div>

                {selectedPlan && (
                  <div
                    className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border px-3 py-2.5"
                    style={{
                      backgroundColor: "rgba(255, 253, 242, 0.85)",
                      borderColor: THEME.border,
                    }}
                  >
                    <div
                      className="min-w-0 flex-1 text-[11px] leading-snug"
                      style={{ color: THEME.muted }}
                    >
                      {t("account.billing.renewHint")}
                    </div>
                    <button
                      type="button"
                      disabled={checkoutBusy || !canPurchase}
                      onClick={() => void handleCheckout()}
                      className={PRIMARY_BUTTON_CLASS}
                    >
                      {checkoutBusy ? (
                        <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <QrCode className="h-3.5 w-3.5" />
                      )}
                      <span>
                        {checkoutBusy
                          ? t("account.billing.checkoutBusy")
                          : t("account.billing.payAlipayRenewBtn", {
                              price: formatMinorAmount(
                                selectedPlan.amountMinor,
                                selectedPlan.currency
                              ),
                            })}
                      </span>
                    </button>
                  </div>
                )}
              </div>
            )}

            {notice && (
              <div
                className="flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px]"
                style={{
                  backgroundColor: "rgba(16, 185, 129, 0.08)",
                  borderColor: "rgba(16, 185, 129, 0.25)",
                  color: "#047857",
                }}
              >
                <Check className="h-3.5 w-3.5 shrink-0" />
                <span>{notice}</span>
              </div>
            )}

            {error && (
              <div
                className="rounded-lg border px-2.5 py-1.5 text-[11px]"
                style={{
                  backgroundColor: "rgba(220, 38, 38, 0.07)",
                  borderColor: "rgba(220, 38, 38, 0.25)",
                  color: "#B91C1C",
                }}
              >
                {error}
              </div>
            )}

            {redeemBlock}
          </div>
        </section>

        {pendingAlipayWebPay && (
          <DesktopAlipayWebPayModal
            checkout={pendingAlipayWebPay}
            cloudOrigin={sync.cloudOrigin}
            onClose={() => setPendingAlipayWebPay(null)}
            onActivated={(sub) => void handleAlipayWebPayActivated(sub)}
          />
        )}
      </div>
    );
  }

  return (
    <div id="desktop-billing-section">
      <div className={GROUP_TITLE_CLASS}>{t("account.billing.groupTitle")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-[13px] font-semibold">
                  {t("account.billing.upgradeTitle")}
                </span>
                {countdown && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#E8844E]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#B4531E]">
                    <Clock className="h-2.5 w-2.5" />
                    {countdown.days >= 1
                      ? t("account.billing.earlyBirdEndsIn", {
                          days: countdown.days,
                        })
                      : t("account.billing.earlyBirdEndsHours", {
                          hours: Math.max(1, countdown.hours),
                        })}
                  </span>
                )}
              </div>
              <p
                className="mt-0.5 text-[11.5px] leading-relaxed"
                style={{ color: THEME.muted }}
              >
                {isTrial
                  ? t("account.billing.upgradeTrialDesc")
                  : t("account.billing.upgradeExpiredDesc")}
              </p>
            </div>
            <button
              type="button"
              onClick={handleOpenWebBilling}
              className={SECONDARY_BUTTON_CLASS}
            >
              <span>{t("account.billing.viewOrdersWeb")}</span>
              <ExternalLink className="h-3 w-3" />
            </button>
          </div>

          {plans.length > 0 && (
            <div
              className={`grid gap-2 ${
                plans.length >= 3 ? "grid-cols-3" : "grid-cols-2"
              }`}
            >
              {plans.map((plan) => {
                const isSelected = selectedPlan?.code === plan.code;
                const monthlyEq = formatMonthlyEquivalent(
                  plan.amountMinor,
                  plan.durationDays,
                  plan.currency
                );
                return (
                  <button
                    key={plan.code}
                    type="button"
                    disabled={!plan.available}
                    onClick={() => {
                      setSelectedCode(plan.code);
                      setError(null);
                    }}
                    className={`relative flex flex-col justify-between rounded-xl border p-2.5 text-left transition ${
                      isSelected
                        ? "border-[#E8844E] bg-[#FFFDF2] shadow-[0_0_0_2px_rgba(232,132,78,0.16)]"
                        : "border-[#E7DDB0] bg-white/50 hover:bg-white/80"
                    } disabled:cursor-not-allowed disabled:opacity-50`}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="truncate text-[11.5px] font-semibold text-[#23201A]">
                        {t(planNameKey(plan.code))}
                      </span>
                      {(plan.earlyBird || plan.recommended) && (
                        <span className="shrink-0 rounded-full bg-[#E8844E]/15 px-1.5 py-0.5 text-[9.5px] font-semibold text-[#B4531E]">
                          {plan.earlyBird
                            ? t("account.billing.earlyBirdTag")
                            : t("account.billing.recommendedTag")}
                        </span>
                      )}
                    </div>

                    <div className="mt-2 flex items-baseline gap-1.5">
                      <span className="text-[18px] font-bold tracking-tight text-[#23201A] tabular-nums">
                        {formatMinorAmount(plan.amountMinor, plan.currency)}
                      </span>
                      {plan.originalAmountMinor &&
                        plan.originalAmountMinor > plan.amountMinor && (
                          <span
                            className="text-[11px] line-through tabular-nums"
                            style={{ color: THEME.faint }}
                          >
                            {formatMinorAmount(
                              plan.originalAmountMinor,
                              plan.currency
                            )}
                          </span>
                        )}
                    </div>

                    <div
                      className="mt-1 text-[10.5px]"
                      style={{ color: THEME.muted }}
                    >
                      {monthlyEq
                        ? t("account.billing.perMonthHint", {
                            price: monthlyEq,
                          })
                        : t("account.billing.durationDays", {
                            days: plan.durationDays,
                          })}
                    </div>
                  </button>
                );
              })}
            </div>
          )}

          {editionMismatch ? (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11px]"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              {t("account.billing.editionMismatch")}
            </div>
          ) : selectedPlan ? (
            <div
              className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border px-3 py-2.5"
              style={{
                backgroundColor: "rgba(255, 253, 242, 0.85)",
                borderColor: THEME.border,
              }}
            >
              <div className="min-w-0 flex-1 text-[11px] leading-snug" style={{ color: THEME.muted }}>
                {sync.region === "cn"
                  ? t("account.billing.noAutoRenewHint")
                  : t("account.billing.autoRenewHint")}
              </div>
              <button
                type="button"
                disabled={checkoutBusy || !canPurchase}
                onClick={() => void handleCheckout()}
                className={PRIMARY_BUTTON_CLASS}
              >
                {checkoutBusy ? (
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                ) : sync.region === "cn" ? (
                  <QrCode className="h-3.5 w-3.5" />
                ) : (
                  <ExternalLink className="h-3.5 w-3.5" />
                )}
                <span>
                  {checkoutBusy
                    ? t("account.billing.checkoutBusy")
                    : !canPurchase
                      ? t("account.billing.planUnavailable")
                      : sync.region === "cn"
                        ? t("account.billing.payAlipayBtn", {
                            price: formatMinorAmount(
                              selectedPlan.amountMinor,
                              selectedPlan.currency
                            ),
                          })
                        : t("account.billing.payCreemBtn", {
                            price: formatMinorAmount(
                              selectedPlan.amountMinor,
                              selectedPlan.currency
                            ),
                          })}
                </span>
              </button>
            </div>
          ) : null}

          {!editionMismatch && plansRes && !canPurchase && selectedPlan?.available && (
            <div
              className="text-[11px]"
              style={{ color: THEME.muted }}
            >
              {t("account.billing.paymentUnavailable")}
            </div>
          )}

          {creemPending && (
            <div
              className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-[11px]"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.10)",
                borderColor: "rgba(232, 132, 78, 0.30)",
                color: "#8A4A24",
              }}
            >
              <span>{t("account.billing.creemPendingHint")}</span>
              <button
                type="button"
                className={SECONDARY_BUTTON_CLASS}
                onClick={() =>
                  void syncBridge
                    .syncNow()
                    .then((next) => {
                      onSyncChange(next);
                      return loadBillingData();
                    })
                    .catch(() => {})
                }
              >
                <RefreshCw className="h-3 w-3" />
                <span>{t("account.billing.refreshStatusBtn")}</span>
              </button>
            </div>
          )}

          {notice && (
            <div
              className="flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px]"
              style={{
                backgroundColor: "rgba(16, 185, 129, 0.08)",
                borderColor: "rgba(16, 185, 129, 0.25)",
                color: "#047857",
              }}
            >
              <Check className="h-3.5 w-3.5 shrink-0" />
              <span>{notice}</span>
            </div>
          )}

          {error && (
            <div
              className="rounded-lg border px-2.5 py-1.5 text-[11px]"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.07)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {error}
            </div>
          )}

          {redeemBlock}
        </div>
      </section>

      {pendingAlipayWebPay && (
        <DesktopAlipayWebPayModal
          checkout={pendingAlipayWebPay}
          cloudOrigin={sync.cloudOrigin}
          onClose={() => setPendingAlipayWebPay(null)}
          onActivated={(sub) => void handleAlipayWebPayActivated(sub)}
        />
      )}

      {pendingNowPay && (
        <DesktopNowPayModal
          checkout={pendingNowPay}
          onClose={() => setPendingNowPay(null)}
          onActivated={(sub) => void handleNowPayActivated(sub)}
        />
      )}
    </div>
  );
}
