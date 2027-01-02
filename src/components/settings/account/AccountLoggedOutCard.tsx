import {
  Cloud,
  Globe,
  Image as ImageIcon,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import {
  formatMinorAmount,
  pickCatalogAnchorPlan,
} from "../../../lib/billingHelpers";
import { syncBridge } from "../../../lib/bridge";
import { useI18n } from "../../../lib/i18n";
import {
  getAuthExpiredAlertKey,
  isAuthExpiredActive,
} from "../../../lib/syncAlert";
import type {
  BillingCatalogResponse,
  CloudRegion,
  SyncSnapshot,
} from "../../../types/sync";
import {
  ACCOUNT_THEME,
  GHOST_BUTTON_CLASS,
  GROUP_TITLE_CLASS,
  PRIMARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
} from "./accountHelpers";

interface AccountLoggedOutCardProps {
  sync: SyncSnapshot;
  busy: boolean;
  actionError: string | null;
  offlineCatalog: BillingCatalogResponse | null;
  runAction: (fn: () => Promise<SyncSnapshot>) => Promise<void>;
}

export function AccountLoggedOutCard({
  sync,
  busy,
  actionError,
  offlineCatalog,
  runAction,
}: AccountLoggedOutCardProps) {
  const { t } = useI18n();
  const authorizing = sync.status === "authorizing";
  const authExpiredActive = isAuthExpiredActive(sync);
  const authExpiredKey = authExpiredActive ? getAuthExpiredAlertKey(sync) : null;
  const anchorPlan = pickCatalogAnchorPlan(offlineCatalog);
  const priceAnchorText = anchorPlan
    ? anchorPlan.earlyBird
      ? t("account.priceAnchorEarlyBird", {
          price: formatMinorAmount(anchorPlan.amountMinor, anchorPlan.currency),
        })
      : anchorPlan.durationDays >= 300
        ? t("account.priceAnchorStandard", {
            price: formatMinorAmount(anchorPlan.amountMinor, anchorPlan.currency),
          })
        : t("account.priceAnchorMonthly", {
            price: formatMinorAmount(anchorPlan.amountMinor, anchorPlan.currency),
          })
    : null;

  const selectRegion = (nextRegion: CloudRegion) => {
    if (authorizing || busy || sync.region === nextRegion) return;
    void runAction(() => syncBridge.setRegion(nextRegion));
  };

  const visibleOfflineError = actionError;

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("account.groupTitle")}</div>

      {authExpiredActive && authExpiredKey && (
        <div
          role="alert"
          className="mb-2.5 flex items-start justify-between gap-2.5 rounded-xl border px-3 py-2.5 text-[11.5px] leading-relaxed"
          style={{
            backgroundColor: "rgba(220, 38, 38, 0.07)",
            borderColor: "rgba(220, 38, 38, 0.25)",
            color: "#991B1B",
          }}
        >
          <div className="min-w-0 flex-1">
            <div className="font-semibold">
              {t("note.syncAlert.authExpiredTitle")}
            </div>
            <p className="mt-0.5 text-[11px] opacity-90">
              {sync.lastError || t("note.syncAlert.authExpiredDesc")}
            </p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() =>
              void runAction(() => syncBridge.dismissSyncAlert(authExpiredKey))
            }
            className="inline-flex h-6 shrink-0 items-center rounded-md border border-red-400/30 bg-white/70 px-2 text-[11px] font-medium text-red-700 transition hover:bg-white"
          >
            {t("note.syncAlert.dismiss")}
          </button>
        </div>
      )}

      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0 flex-1">
              <div className="text-[13.5px] font-semibold leading-snug">
                {t("account.offlineTitle")}
              </div>
              <p
                className="mt-1 text-[11.5px] leading-relaxed"
                style={{ color: ACCOUNT_THEME.muted }}
              >
                {t("account.offlineDesc")}
              </p>
            </div>
            <div className="flex shrink-0 flex-col items-end gap-1">
              {priceAnchorText ? (
                <span className="rounded-full bg-[#E8844E]/15 px-2.5 py-0.5 text-[10.5px] font-semibold text-[#B4531E]">
                  {priceAnchorText}
                </span>
              ) : (
                <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                  {t("account.offlineBadge")}
                </span>
              )}
            </div>
          </div>

          <div
            className="h-px"
            style={{ backgroundColor: ACCOUNT_THEME.border }}
          />

          <div>
            <div className="mb-1.5 text-[11.5px] font-semibold">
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
                  style={{ color: ACCOUNT_THEME.muted }}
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
                  style={{ color: ACCOUNT_THEME.muted }}
                >
                  {sync.region === "global"
                    ? sync.cloudOrigin.replace(/^https?:\/\//, "")
                    : "note-global.daybreaker.cn"}
                </span>
              </button>
            </div>
            <p
              className="mt-1.5 text-[10.5px] leading-relaxed"
              style={{ color: ACCOUNT_THEME.muted }}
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
            <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
              <div className="flex flex-wrap items-center gap-2.5">
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} h-8 px-3.5`}
                  disabled={busy}
                  onClick={() => void runAction(() => syncBridge.startLogin())}
                >
                  <Cloud className="h-3.5 w-3.5" />
                  <span>
                    {authExpiredActive
                      ? t("note.syncAlert.reSignIn")
                      : t("account.signInTrialBtn")}
                  </span>
                </button>
                <span
                  className="text-[10.5px]"
                  style={{ color: ACCOUNT_THEME.faint }}
                >
                  {t("account.pkceHint")}
                </span>
              </div>
            </div>
          )}

          {visibleOfflineError && (
            <div
              className="rounded-lg border px-2.5 py-1.5 text-[11px]"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.07)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {visibleOfflineError}
            </div>
          )}
        </div>
      </section>

      <div className={GROUP_TITLE_CLASS}>
        {t("account.benefitsGroupTitle")}
      </div>
      <div className="grid grid-cols-2 gap-2.5">
        {[
          {
            icon: Cloud,
            title: t("account.feature.syncTitle"),
            desc: t("account.feature.syncDesc"),
          },
          {
            icon: Sparkles,
            title: t("account.feature.mcpTitle"),
            desc: t("account.feature.mcpDesc"),
          },
          {
            icon: Globe,
            title: t("account.feature.webTitle"),
            desc: t("account.feature.webDesc"),
          },
          {
            icon: ImageIcon,
            title: t("account.feature.assetsTitle"),
            desc: t("account.feature.assetsDesc"),
          },
        ].map(({ icon: FeatureIcon, title, desc }) => (
          <div
            key={title}
            className="flex items-start gap-2.5 rounded-xl border p-3"
            style={SECTION_CARD_STYLE}
          >
            <span className="mt-0.5 grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-[#E8844E]/12 text-[#D66F39]">
              <FeatureIcon className="h-3.5 w-3.5" />
            </span>
            <div className="min-w-0">
              <div className="text-[12px] font-semibold leading-snug text-[#23201A]">
                {title}
              </div>
              <p
                className="mt-0.5 text-[11px] leading-relaxed"
                style={{ color: ACCOUNT_THEME.muted }}
              >
                {desc}
              </p>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
