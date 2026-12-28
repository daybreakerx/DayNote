import { ExternalLink, QrCode, RefreshCw, X } from "lucide-react";
import QRCode from "qrcode";
import { useEffect, useRef, useState } from "react";
import {
  formatMinorAmount,
  isDirectImageUrl,
} from "../lib/billingHelpers";
import { noteBridge, syncBridge } from "../lib/bridge";
import { useI18n, type TranslationKey } from "../lib/i18n";
import type { NowPayCheckoutInfo, SubscriptionSummary } from "../types/sync";

interface DesktopNowPayModalProps {
  checkout: NowPayCheckoutInfo;
  onClose: () => void;
  onActivated: (subscription: SubscriptionSummary) => void;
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

export function DesktopNowPayModal({
  checkout,
  onClose,
  onActivated,
}: DesktopNowPayModalProps) {
  const { t } = useI18n();
  const [qrSrc, setQrSrc] = useState<string | null>(null);
  const [qrFailed, setQrFailed] = useState(false);
  const [pollState, setPollState] = useState<"polling" | "paused" | "expired">(
    "polling"
  );
  const [checking, setChecking] = useState(false);
  const [checkHint, setCheckHint] = useState<string | null>(null);

  const onActivatedRef = useRef(onActivated);
  onActivatedRef.current = onActivated;
  const qrEpochRef = useRef(0);
  const fallbackAttemptedRef = useRef(false);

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
    const epoch = ++qrEpochRef.current;
    fallbackAttemptedRef.current = false;
    const primarySource =
      checkout.purchaseQrCode?.trim() || checkout.checkoutUrl.trim();
    if (!primarySource) {
      setQrSrc(null);
      setQrFailed(true);
      return;
    }
    if (isDirectImageUrl(primarySource)) {
      setQrSrc(primarySource);
      setQrFailed(false);
      return;
    }
    setQrSrc(null);
    setQrFailed(false);
    void QRCode.toDataURL(primarySource, {
      width: 216,
      margin: 2,
      errorCorrectionLevel: "M",
    })
      .then((dataUrl) => {
        if (qrEpochRef.current === epoch) {
          setQrSrc(dataUrl);
          setQrFailed(false);
        }
      })
      .catch(() => {
        if (qrEpochRef.current === epoch) {
          setQrSrc(null);
          setQrFailed(true);
        }
      });
    return () => {
      qrEpochRef.current += 1;
    };
  }, [checkout.purchaseQrCode, checkout.checkoutUrl]);

  const handleQrImageError = () => {
    const primarySource =
      checkout.purchaseQrCode?.trim() || checkout.checkoutUrl.trim();
    const fallbackUrl = checkout.checkoutUrl.trim();
    if (
      !fallbackAttemptedRef.current &&
      primarySource &&
      isDirectImageUrl(primarySource) &&
      fallbackUrl &&
      fallbackUrl !== primarySource &&
      !isDirectImageUrl(fallbackUrl)
    ) {
      fallbackAttemptedRef.current = true;
      const epoch = qrEpochRef.current;
      void QRCode.toDataURL(fallbackUrl, {
        width: 216,
        margin: 2,
        errorCorrectionLevel: "M",
      })
        .then((dataUrl) => {
          if (qrEpochRef.current === epoch) {
            setQrSrc(dataUrl);
            setQrFailed(false);
          }
        })
        .catch(() => {
          if (qrEpochRef.current === epoch) {
            setQrSrc(null);
            setQrFailed(true);
          }
        });
      return;
    }
    setQrFailed(true);
  };

  // Stepped silent polling: 0-60s every 4s, 60-300s every 10s, stop at 5 min or 429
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
      if (typeof document !== "undefined" && document.visibilityState === "hidden") {
        return;
      }
      const delay = elapsed < FAST_WINDOW_MS ? 4000 : 10_000;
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
      if (typeof document !== "undefined" && document.visibilityState === "hidden") {
        return;
      }
      inFlight = true;
      try {
        const res = await syncBridge.consultNowPayEntitlement(outOrderNo);
        if (cancelled) return;
        if (res.active && res.subscription) {
          stopped = true;
          clearTimer();
          onActivatedRef.current(res.subscription);
          return;
        }
      } catch (err) {
        if (cancelled) return;
        const msg = err instanceof Error ? err.message : String(err);
        if (msg.includes("HTTP_429") || msg.includes("429")) {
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

    const handleVisibility = () => {
      if (cancelled || stopped) return;
      if (document.visibilityState === "hidden") {
        clearTimer();
      } else {
        if (Date.now() - startedAt >= MAX_DURATION_MS) {
          stopped = true;
          setPollState("expired");
          return;
        }
        clearTimer();
        void pollOnce();
      }
    };

    setPollState("polling");
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", handleVisibility);
    }
    scheduleNext();

    return () => {
      cancelled = true;
      stopped = true;
      clearTimer();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", handleVisibility);
      }
    };
  }, [checkout.outOrderNo]);

  const handleManualConsult = async () => {
    if (checking) return;
    setChecking(true);
    setCheckHint(null);
    try {
      const res = await syncBridge.consultNowPayEntitlement(checkout.outOrderNo);
      if (res.active && res.subscription) {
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

  const canOpenBrowser =
    Boolean(checkout.checkoutUrl.trim()) &&
    !isDirectImageUrl(checkout.checkoutUrl);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={t("account.billing.nowpay.title")}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[#23201A]/45 p-4 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="w-full max-w-[330px] rounded-2xl border p-4 shadow-2xl"
        style={{
          backgroundColor: "#FFFDF2",
          borderColor: "#E7DDB0",
          color: "#23201A",
        }}
      >
        <div className="flex items-start justify-between gap-2">
          <div className="flex items-center gap-2">
            <span className="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-[#E8844E]/15 text-[#E8844E]">
              <QrCode className="h-4 w-4" />
            </span>
            <div>
              <h3 className="text-[13.5px] font-semibold leading-tight">
                {t("account.billing.nowpay.title")}
              </h3>
              <p className="mt-0.5 text-[11px]" style={{ color: "#7A725A" }}>
                {t(skuTitleKey(checkout.skuCode))} ·{" "}
                <span className="font-semibold text-[#C8642E]">
                  {formatMinorAmount(checkout.amountFen, "CNY")}
                </span>
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label={t("common.close")}
            onClick={onClose}
            className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <p
          className="mt-2.5 text-[11px] leading-relaxed"
          style={{ color: "#7A725A" }}
        >
          {t("account.billing.nowpay.desc")}
        </p>

        <div
          className="mt-3 flex flex-col items-center rounded-xl border p-3.5"
          style={{
            backgroundColor: "#FCF6CE",
            borderColor: "#E7DDB0",
          }}
        >
          {qrSrc && !qrFailed ? (
            <img
              src={qrSrc}
              alt={t("account.billing.nowpay.title")}
              referrerPolicy="no-referrer"
              onError={handleQrImageError}
              className="h-44 w-44 rounded-lg border border-[#E7DDB0] bg-white p-2 object-contain shadow-xs"
            />
          ) : (
            <div className="flex h-36 w-full flex-col items-center justify-center rounded-lg border border-dashed border-[#DCCF9C] bg-white/60 px-3 text-center text-[11px] text-[#7A725A]">
              <QrCode className="mb-1.5 h-7 w-7 text-[#E8844E]" />
              <span>{t("account.billing.nowpay.fallbackNote")}</span>
            </div>
          )}
          <div
            className="mt-2 font-mono text-[10px]"
            style={{ color: "#A79E80" }}
          >
            {t("account.billing.nowpay.orderNo", {
              orderNo: checkout.outOrderNo,
            })}
          </div>
        </div>

        <p
          className="mt-2.5 text-center text-[11px]"
          style={{ color: "#7A725A" }}
        >
          {pollState === "polling"
            ? t("account.billing.nowpay.polling")
            : pollState === "paused"
              ? t("account.billing.nowpay.paused")
              : t("account.billing.nowpay.expired")}
        </p>

        {checkHint && (
          <div
            className="mt-2 rounded-lg border px-2.5 py-1.5 text-center text-[11px]"
            style={{
              backgroundColor: "rgba(232, 132, 78, 0.10)",
              borderColor: "rgba(232, 132, 78, 0.30)",
              color: "#8A4A24",
            }}
          >
            {checkHint}
          </div>
        )}

        <div className="mt-3 flex flex-col gap-2">
          <button
            type="button"
            disabled={checking}
            onClick={() => void handleManualConsult()}
            className="inline-flex h-8 w-full items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-xs transition hover:bg-[#DD763F] active:bg-[#D06D38] disabled:opacity-55"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${checking ? "animate-spin" : ""}`}
            />
            <span>
              {checking
                ? t("account.billing.nowpay.checking")
                : t("account.billing.nowpay.checkBtn")}
            </span>
          </button>
          {canOpenBrowser && (
            <button
              type="button"
              onClick={() =>
                void noteBridge
                  .openExternalUrl(checkout.checkoutUrl)
                  .catch(() => {})
              }
              className="inline-flex h-7 w-full items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-[11.5px] font-medium text-[#23201A] transition hover:bg-[#FFF6D6]"
            >
              <ExternalLink className="h-3 w-3" />
              <span>{t("account.billing.nowpay.openBrowser")}</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
