import type {
  BillingCatalogPlan,
  BillingCatalogResponse,
  BillingPlansResponse,
  CloudRegion,
  SubscriptionSummary,
  SyncSnapshot,
} from "../types/sync";

export interface DesktopPlanOption {
  code: string;
  durationDays: number;
  amountMinor: number;
  originalAmountMinor: number | null;
  currency: "CNY" | "USD" | string;
  earlyBird: boolean;
  recommended: boolean;
  available: boolean;
  skuId?: string;
}

export type DesktopBillingViewMode = "pro_active" | "upgrade_eligible";

/**
 * Mirrors DayNote-Cloud's direct image URL check (including Alipay NowPay `show.htm`
 * endpoints that return a PNG stream directly).
 */
export function isDirectImageUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (trimmed.startsWith("data:image/")) return true;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== "https:") {
      return false;
    }
    if (/\.(png|jpe?g|webp|svg|gif)$/i.test(parsed.pathname)) {
      return true;
    }
    const host = parsed.hostname.toLowerCase();
    const path = parsed.pathname.toLowerCase();
    if (
      ((host === "mobilecodec.alipay.com" && path === "/show.htm") ||
        (host === "qr.alipay.com" && path === "/paipai/show.htm")) &&
      parsed.searchParams.get("code")?.trim()
    ) {
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

export function formatMinorAmount(amountMinor: number, currency: string): string {
  const major = amountMinor / 100;
  const formatted = Number.isInteger(major) ? String(major) : major.toFixed(2);
  return currency.toUpperCase() === "USD" ? `$${formatted}` : `¥${formatted}`;
}

export function formatMonthlyEquivalent(
  amountMinor: number,
  durationDays: number,
  currency: string
): string | null {
  if (durationDays <= 35 || amountMinor <= 0) return null;
  const months = Math.max(1, Math.round(durationDays / 30));
  const perMonth = amountMinor / 100 / months;
  const rounded = perMonth >= 10 ? perMonth.toFixed(0) : perMonth.toFixed(1);
  const symbol = currency.toUpperCase() === "USD" ? "$" : "¥";
  return `${symbol}${rounded}`;
}

export function computeEarlyBirdCountdown(
  earlyBirdEndsAt: string | null | undefined,
  nowMs: number = Date.now()
): { days: number; hours: number } | null {
  if (!earlyBirdEndsAt) return null;
  const endMs = Date.parse(earlyBirdEndsAt);
  if (Number.isNaN(endMs) || endMs <= nowMs) return null;
  const remainingMs = endMs - nowMs;
  const days = Math.floor(remainingMs / (24 * 3600 * 1000));
  const hours = Math.floor((remainingMs % (24 * 3600 * 1000)) / (3600 * 1000));
  return { days, hours };
}

export function isActiveTrialSubscription(
  sync: Pick<SyncSnapshot, "status" | "subscription"> | null | undefined,
  nowMs: number = Date.now()
): boolean {
  const sub = sync?.subscription;
  if (!sub) return false;
  if (sync.status === "expired_readonly" || !sub.writable) return false;
  if (sub.status !== "trial") return false;
  const endMs = Date.parse(sub.currentPeriodEnd);
  if (Number.isNaN(endMs)) return true;
  return endMs > nowMs;
}

export function isActivePaidSubscription(
  sub: SubscriptionSummary | null | undefined,
  nowMs: number = Date.now()
): boolean {
  if (!sub) return false;
  if (sub.status !== "active" && sub.status !== "canceled") return false;
  const endMs = Date.parse(sub.currentPeriodEnd);
  if (Number.isNaN(endMs)) return sub.writable;
  return endMs > nowMs && sub.writable;
}

/**
 * Paid active Pro members (including unexpired canceled-autorenew) see a calm
 * active membership card; trial, expired, or past-due users see upgrade plans.
 */
export function resolveBillingViewMode(
  sync: SyncSnapshot | null | undefined,
  nowMs: number = Date.now()
): DesktopBillingViewMode {
  if (!sync?.loggedIn) return "upgrade_eligible";
  if (isActivePaidSubscription(sync.subscription, nowMs)) {
    return "pro_active";
  }
  return "upgrade_eligible";
}

/**
 * Merges public `GET /v1/billing/catalog` pricing with authenticated `GET /v1/billing/plans`
 * availability and NowPay charging options so prices stay synced with the server.
 */
export function mergeDesktopPlans(
  catalog: BillingCatalogResponse | null,
  plansRes: BillingPlansResponse | null,
  region: CloudRegion
): DesktopPlanOption[] {
  const currency =
    plansRes?.currency || catalog?.currency || (region === "global" ? "USD" : "CNY");

  const skuIdByCode = new Map<string, string>();
  const amountOverrideByCode = new Map<string, number>();
  const availabilityByCode = new Map<string, boolean>();

  if (plansRes?.chargingOptions) {
    for (const opt of plansRes.chargingOptions) {
      const code = String(opt.skuCode || opt.code || "").trim();
      const skuId = typeof opt.skuId === "string" ? opt.skuId.trim() : "";
      if (code && skuId) skuIdByCode.set(code, skuId);
      const amt =
        typeof opt.amountFen === "number"
          ? opt.amountFen
          : typeof opt.amountMinor === "number"
            ? opt.amountMinor
            : undefined;
      if (code && typeof amt === "number" && amt > 0) {
        amountOverrideByCode.set(code, amt);
      }
    }
  }

  if (plansRes?.skus) {
    for (const sku of plansRes.skus) {
      const code = String(sku.skuCode || sku.code || "").trim();
      if (!code) continue;
      if (typeof sku.skuId === "string" && sku.skuId.trim() && !skuIdByCode.has(code)) {
        skuIdByCode.set(code, sku.skuId.trim());
      }
      if (typeof sku.amountFen === "number" && sku.amountFen > 0 && !amountOverrideByCode.has(code)) {
        amountOverrideByCode.set(code, sku.amountFen);
      }
    }
  }

  if (plansRes?.plans) {
    for (const plan of plansRes.plans) {
      const code = String(plan.planCode || plan.skuCode || plan.code || "").trim();
      if (!code) continue;
      if (typeof plan.available === "boolean") {
        availabilityByCode.set(code, plan.available);
      }
      const amt =
        typeof plan.amountCents === "number"
          ? plan.amountCents
          : typeof plan.amountMinor === "number"
            ? plan.amountMinor
            : undefined;
      if (typeof amt === "number" && amt > 0) {
        amountOverrideByCode.set(code, amt);
      }
    }
  }

  const basePlans: BillingCatalogPlan[] = catalog?.plans?.length
    ? catalog.plans
    : [];

  if (basePlans.length > 0) {
    return basePlans.map((plan) => ({
      code: plan.code,
      durationDays: plan.durationDays,
      amountMinor: amountOverrideByCode.get(plan.code) ?? plan.amountMinor,
      originalAmountMinor: plan.originalAmountMinor ?? null,
      currency: plan.currency || currency,
      earlyBird: Boolean(plan.earlyBird || plan.code.includes("earlybird")),
      recommended: Boolean(plan.recommended || plan.code.includes("yearly")),
      available: availabilityByCode.get(plan.code) ?? plan.available,
      skuId: skuIdByCode.get(plan.code),
    }));
  }

  // Fallback if catalog wasn't loaded yet but plansRes has entries
  if (region === "cn" && plansRes?.skus?.length) {
    return plansRes.skus
      .map((sku): DesktopPlanOption | null => {
        const code = String(sku.skuCode || sku.code || "").trim();
        if (!code) return null;
        return {
          code,
          durationDays: Number(sku.durationDays ?? 30),
          amountMinor:
            amountOverrideByCode.get(code) ?? Number(sku.amountFen ?? 0),
          originalAmountMinor:
            typeof sku.originalAmountFen === "number" ? sku.originalAmountFen : null,
          currency: "CNY",
          earlyBird: Boolean(sku.earlyBird || code.includes("earlybird")),
          recommended: code.includes("yearly"),
          available: true,
          skuId: skuIdByCode.get(code),
        };
      })
      .filter((x): x is DesktopPlanOption => x !== null && x.amountMinor > 0);
  }

  if (region === "global" && plansRes?.plans?.length) {
    return plansRes.plans
      .map((plan): DesktopPlanOption | null => {
        const code = String(plan.planCode || plan.skuCode || plan.code || "").trim();
        if (!code) return null;
        return {
          code,
          durationDays: Number(plan.durationDays ?? 30),
          amountMinor:
            amountOverrideByCode.get(code) ??
            Number(plan.amountCents ?? plan.amountMinor ?? 0),
          originalAmountMinor:
            typeof plan.originalAmountCents === "number"
              ? plan.originalAmountCents
              : typeof plan.originalAmountMinor === "number"
                ? plan.originalAmountMinor
                : null,
          currency: "USD",
          earlyBird: Boolean(plan.earlyBird || code.includes("earlybird")),
          recommended: code.includes("yearly"),
          available: plan.available !== false,
        };
      })
      .filter((x): x is DesktopPlanOption => x !== null && x.amountMinor > 0);
  }

  return [];
}

/**
 * Picks the highlight price anchor (prefers recommended/early-bird yearly plan)
 * for display on the logged-out Account header badge.
 */
export function pickCatalogAnchorPlan(
  catalog: BillingCatalogResponse | null
): BillingCatalogPlan | null {
  if (!catalog?.plans.length) return null;
  const available = catalog.plans.filter((p) => p.available);
  const pool = available.length > 0 ? available : catalog.plans;
  return (
    pool.find((p) => p.recommended) ||
    pool.find((p) => p.earlyBird) ||
    pool[pool.length - 1] ||
    null
  );
}

const ALLOWED_ALIPAY_GATEWAY_HOSTS = new Set([
  "openapi.alipay.com",
  "openapi-sandbox.dl.alipaydev.com",
]);

/**
 * Parses Alipay's server-generated POST form HTML without executing any inline
 * `<script>` tags (required by Tauri's strict `script-src 'self'` CSP), validates
 * the gateway host, and submits a clean DOM `<form>` into `targetFrameName`.
 */
export function submitAlipayPaymentHtml(
  paymentHtml: string,
  targetFrameName?: string
): void {
  const parser = new DOMParser();
  const doc = parser.parseFromString(paymentHtml, "text/html");
  const sourceForm = doc.querySelector("form");
  if (!sourceForm) {
    throw new Error("Invalid Alipay payment form payload");
  }
  const action = sourceForm.getAttribute("action")?.trim() ?? "";
  let parsedAction: URL;
  try {
    parsedAction = new URL(action);
  } catch {
    throw new Error("Invalid Alipay gateway action URL");
  }
  if (
    parsedAction.protocol !== "https:" ||
    !ALLOWED_ALIPAY_GATEWAY_HOSTS.has(parsedAction.hostname.toLowerCase())
  ) {
    throw new Error(`Unexpected Alipay gateway host: ${parsedAction.hostname}`);
  }

  const form = document.createElement("form");
  form.method =
    (sourceForm.getAttribute("method") || "POST").toUpperCase() === "GET"
      ? "GET"
      : "POST";
  form.action = parsedAction.toString();
  form.style.display = "none";
  if (targetFrameName) {
    form.target = targetFrameName;
  }

  for (const input of Array.from(sourceForm.querySelectorAll("input"))) {
    const name = input.getAttribute("name");
    if (!name) continue;
    const cloned = document.createElement("input");
    cloned.type = "hidden";
    cloned.name = name;
    cloned.value = input.getAttribute("value") ?? "";
    form.appendChild(cloned);
  }

  document.body.appendChild(form);
  form.submit();
  if (targetFrameName) {
    window.setTimeout(() => {
      form.remove();
    }, 1000);
  }
}
