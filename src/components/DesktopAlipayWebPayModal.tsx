import { ExternalLink, QrCode, RefreshCw, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import {
  formatMinorAmount,
  submitAlipayPaymentHtml,
} from "../lib/billingHelpers";
import { noteBridge, syncBridge } from "../lib/bridge";
import { useI18n, type TranslationKey } from "../lib/i18n";
import type {
  AlipayWebPayCheckoutInfo,
  SubscriptionSummary,
} from "../types/sync";

interface DesktopAlipayWebPayModalProps {
  checkout: AlipayWebPayCheckoutInfo;
  cloudOrigin: string;
  onClose: () => void;
  onActivated: (subscription: SubscriptionSummary | null) => void;
}

function skuTitleKey(skuCode: string): TranslationKey {
  switch (skuCode) {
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

export function DesktopAlipayWebPayModal({
  checkout,
  cloudOrigin,
  onClose,
  onActivated,
}: DesktopAlipayWebPayModalProps) {
  const { t } = useI18n();
  const rawId = useId();
  const iframeName = `dn-desktop-alipay-qr-${rawId.replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const [iframeLoaded, setIframeLoaded] = useState(false);
  const [qrFailed, setQrFailed] = useState(false);
  const [pollState, setPollState] = useState<"polling" | "paused" | "expired">(
    "polling"
  );
  const [checking, setChecking] = useState(false);
  const [checkHint, setCheckHint] = useState<string | null>(null);

  const onActivatedRef = useRef(onActivated);
  onActivatedRef.current = onActivated;
  const submittedOrderRef = useRef<string | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  useEffect(() => {
    if (submittedOrderRef.current === checkout.outOrderNo) return;
    submittedOrderRef.current = checkout.outOrderNo;
    setIframeLoaded(false);
    setQrFailed(false);
    try {
      submitAlipayPaymentHtml(checkout.paymentHtml, iframeName);
    } catch {
      setQrFailed(true);
    }
  }, [checkout.outOrderNo, checkout.paymentHtml, iframeName]);

  // Stepped silent polling: 0-60s every 3s, 60-300s every 8s, stop at 5 min or 429
  useEffect(() => {
    const outOrderNo = checkout.outOrderNo;
    const startedAt = Date.now();
    const MAX_DURATION_MS = 300_000;
    const FAST_WINDOW_MS = 60_000;
    let cancelled = false;
    let stopped = false;
    let inFlight = false;
    let timerId: ReturnType<typeof setTimeout> | null = null;

    const clearTimer = () => {
      if (timerId !== null) {
        clearTimeout(timerId);
        timerId = null;
      }
    };

    const scheduleNext = () => {
      clearTimer();
      if (cancelled || stopped) return;
      const elapsed = Date.now() - startedAt;
      if (elapsed >= MAX_DURATION_MS) {
        stopped = true;
        setPollState("expired");
        return;
      }
      if (document.visibilityState === "hidden") {
        return;
      }
      const delay = elapsed < FAST_WINDOW_MS ? 3000 : 8000;
      timerId = setTimeout(() => {
        void pollOnce();
      }, delay);
    };

    const pollOnce = async () => {
      if (cancelled || stopped || inFlight) return;
      if (Date.now() - startedAt >= MAX_DURATION_MS) {
        stopped = true;
        setPollState("expired");
        return;
      }
      if (document.visibilityState === "hidden") {
        return;
      }
      inFlight = true;
      try {
        const res = await syncBridge.queryAlipayWebPayOrderStatus(outOrderNo);
        if (cancelled) return;
        if (res.orderStatus === "paid") {
          stopped = true;
          clearTimer();
          onActivatedRef.current(res.subscription);
          return;
        }
        if (res.orderStatus === "failed") {
          stopped = true;
          clearTimer();
          setPollState("expired");
          return;
        }
      } catch (err) {
        if (cancelled) return;
        const msg = err instanceof Error ? err.message : String(err);
        if (msg.includes("HTTP_429")) {
          stopped = true;
          clearTimer();
          setPollState("paused");
          return;
        }
      } finally {
        inFlight = false;
      }
      scheduleNext();
    };

    const handleVisibilityChange = () => {
      if (cancelled || stopped) return;
      if (document.visibilityState === "hidden") {
        clearTimer();
      } else {
        clearTimer();
        void pollOnce();
      }
    };

    setPollState("polling");
    document.addEventListener("visibilitychange", handleVisibilityChange);
    scheduleNext();

    return () => {
      cancelled = true;
      stopped = true;
      clearTimer();
      document.removeEventListener("visibilitychange", handleVisibilityChange);
    };
  }, [checkout.outOrderNo]);

  const handleManualCheck = async () => {
    if (checking) return;
    setChecking(true);
    setCheckHint(null);
    try {
      const res = await syncBridge.queryAlipayWebPayOrderStatus(
        checkout.outOrderNo
      );
      if (res.orderStatus === "paid") {
        onActivated(res.subscription);
        return;
      }
      setCheckHint(t("account.billing.nowpay.notPaidYet"));
    } catch (err) {
      setCheckHint(err instanceof Error ? err.message : String(err));
    } finally {
      setChecking(false);
    }
  };

  const handleOpenWebBilling = () => {
    const base = cloudOrigin.replace(/\/+$/, "");
    void noteBridge.openExternalUrl(`${base}/?tab=billing`).catch(() => {});
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={t("account.billing.nowpay.title")}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="w-full max-w-[360px] rounded-2xl border p-5 shadow-2xl"
        style={{
          backgroundColor: "#FFFDF2",
          borderColor: "#E7DDB0",
          color: "#23201A",
        }}
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <span className="grid h-7 w-7 place-items-center rounded-lg bg-[#E8844E]/15 text-[#E8844E]">
              <QrCode className="h-4 w-4" />
            </span>
            <div>
              <h3 className="text-sm font-semibold">
                {t("account.billing.nowpay.title")}
              </h3>
              <p className="text-[11px] text-[#7A725A]">
                {t(skuTitleKey(checkout.skuCode))} ·{" "}
                <span className="font-semibold text-[#C8642D] tabular-nums">
                  {formatMinorAmount(checkout.amountFen, "CNY")}
                </span>
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t("common.close")}
            className="grid h-7 w-7 place-items-center rounded-lg text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="mt-2.5 text-[11.5px] leading-relaxed text-[#7A725A]">
          {t("account.billing.nowpay.desc")}
        </p>

        <div
          className="mt-3.5 flex flex-col items-center rounded-xl border p-3.5"
          style={{
            backgroundColor: "rgba(255, 255, 255, 0.72)",
            borderColor: "#E7DDB0",
          }}
        >
          {qrFailed ? (
            <div className="flex h-[220px] w-[220px] flex-col items-center justify-center gap-2.5 rounded-lg border border-dashed border-[#DCCF9C] bg-[#FFFBEA] p-4 text-center text-[11.5px] text-[#7A725A]">
              <span>{t("account.billing.nowpay.fallbackNote")}</span>
              <button
                type="button"
                onClick={handleOpenWebBilling}
                className="inline-flex items-center gap-1.5 rounded-lg bg-[#E8844E] px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-[#DD763F]"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                <span>{t("account.billing.nowpay.openWebBilling")}</span>
              </button>
            </div>
          ) : (
            <div className="relative flex items-center justify-center rounded-xl border border-[#E7DDB0] bg-white p-3 shadow-xs">
              <div className="relative h-[220px] w-[220px] overflow-hidden">
                {!iframeLoaded && (
                  <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 bg-white text-[11.5px] text-[#7A725A]">
                    <RefreshCw className="h-4 w-4 animate-spin text-[#E8844E]" />
                    <span>{t("account.billing.nowpay.loadingQr")}</span>
                  </div>
                )}
                <iframe
                  name={iframeName}
                  title={t("account.billing.nowpay.title")}
                  onLoad={() => setIframeLoaded(true)}
                  className="block h-[220px] w-[220px] border-0"
                  scrolling="no"
                />
              </div>
            </div>
          )}

          <div className="mt-2.5 text-[10.5px] font-mono text-[#A79E80]">
            {t("account.billing.nowpay.orderNo", {
              orderNo: checkout.outOrderNo,
            })}
          </div>
        </div>

        <div className="mt-3 flex items-center justify-center gap-1.5 text-[11px] text-[#7A725A]">
          {pollState === "polling" && (
            <RefreshCw className="h-3 w-3 animate-spin text-[#E8844E]" />
          )}
          <span>
            {pollState === "polling"
              ? t("account.billing.nowpay.polling")
              : pollState === "paused"
                ? t("account.billing.nowpay.paused")
                : t("account.billing.nowpay.expired")}
          </span>
        </div>

        {checkHint && (
          <div className="mt-2 rounded-lg border border-[#E8844E]/30 bg-[#E8844E]/10 px-2.5 py-1.5 text-center text-[11px] text-[#8A4A24]">
            {checkHint}
          </div>
        )}

        <div className="mt-3.5 flex items-center gap-2">
          <button
            type="button"
            disabled={checking}
            onClick={() => void handleManualCheck()}
            className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] disabled:opacity-60"
          >
            {checking && <RefreshCw className="h-3.5 w-3.5 animate-spin" />}
            <span>
              {checking
                ? t("account.billing.nowpay.checking")
                : t("account.billing.nowpay.checkBtn")}
            </span>
          </button>
          <button
            type="button"
            onClick={handleOpenWebBilling}
            className="inline-flex h-8 items-center justify-center gap-1 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] transition hover:bg-[#FFF6D6]"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            <span>{t("account.billing.nowpay.openWebBilling")}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
