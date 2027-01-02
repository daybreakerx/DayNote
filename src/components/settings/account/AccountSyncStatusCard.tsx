import { AlertTriangle, FolderOpen, RefreshCw, X } from "lucide-react";
import { syncBridge } from "../../../lib/bridge";
import { useI18n } from "../../../lib/i18n";
import type { SyncSnapshot } from "../../../types/sync";
import {
  ACCOUNT_THEME,
  formatBytes,
  formatSyncTime,
  GHOST_BUTTON_CLASS,
  GROUP_TITLE_CLASS,
  resolveAutoSyncBadge,
  SECONDARY_BUTTON_CLASS,
  SECTION_CARD_CLASS,
  SECTION_CARD_STYLE,
} from "./accountHelpers";

interface AccountSyncStatusCardProps {
  sync: SyncSnapshot;
  busy: boolean;
  actionError: string | null;
  isExpired: boolean;
  isSyncing: boolean;
  isDeletionPending: boolean;
  showSyncSpinner: boolean;
  onNavigateGeneral: () => void;
  runAction: (fn: () => Promise<SyncSnapshot>) => Promise<void>;
}

export function AccountSyncStatusCard({
  sync,
  busy,
  actionError,
  isExpired,
  isSyncing,
  isDeletionPending,
  showSyncSpinner,
  onNavigateGeneral,
  runAction,
}: AccountSyncStatusCardProps) {
  const { t } = useI18n();
  const showPreflight = sync.preflight.hasWarnings && !sync.preflightDismissed;

  const noteCount = sync.quota?.noteCount ?? 0;
  const noteQuota =
    sync.quota?.noteQuotaCount ?? sync.subscription?.noteQuotaCount ?? 2000;
  const storageUsed = sync.quota?.storageUsedBytes ?? 0;
  const storageQuota =
    sync.quota?.storageQuotaBytes ??
    sync.subscription?.storageQuotaBytes ??
    1024 * 1024 * 1024;
  const notePct =
    noteQuota > 0 ? Math.min(100, Math.round((noteCount / noteQuota) * 100)) : 0;
  const storagePct =
    storageQuota > 0
      ? Math.min(100, Math.round((storageUsed / storageQuota) * 100))
      : 0;

  return (
    <>
      <div className={GROUP_TITLE_CLASS}>{t("account.syncGroupTitle")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-[13px] font-semibold">
                  {t("account.autoSync")}
                </span>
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
                          {t("account.status.syncedWithConflicts", {
                            count: sync.conflicts.length,
                          })}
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
                          {t("account.status.synced")} ·{" "}
                          {formatSyncTime(sync.lastSyncedAt, t)}
                        </span>
                      );
                  }
                })()}
              </div>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: ACCOUNT_THEME.muted }}
              >
                {t("account.syncScopeDesc")}
              </div>
            </div>

            <div className="flex shrink-0 items-center gap-2">
              <button
                type="button"
                className={SECONDARY_BUTTON_CLASS}
                disabled={
                  busy ||
                  isSyncing ||
                  (!isExpired && !isDeletionPending && !sync.syncEnabled)
                }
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
                      ? ACCOUNT_THEME.accent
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
                    {t("account.conflictsSummary", {
                      count: sync.conflicts.length,
                    })}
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
                    {t("account.warningsSummary", {
                      count: sync.warnings.length,
                    })}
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

          {(actionError || sync.lastError) &&
            (() => {
              const syncErrorText = actionError || sync.lastError || "";
              const isFolderBoundConflict =
                syncErrorText.includes("已绑定其他账号") ||
                syncErrorText.toLowerCase().includes("bound to another account");
              return (
                <div
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-[11px]"
                  style={{
                    backgroundColor: "rgba(220, 38, 38, 0.07)",
                    borderColor: "rgba(220, 38, 38, 0.25)",
                    color: "#B91C1C",
                  }}
                >
                  <span className="min-w-0 flex-1 leading-relaxed">
                    {syncErrorText}
                  </span>
                  {isFolderBoundConflict && onNavigateGeneral && (
                    <button
                      type="button"
                      onClick={onNavigateGeneral}
                      className="inline-flex h-6 shrink-0 items-center gap-1 rounded-md border border-[#DC2626]/30 bg-white/85 px-2 text-[11px] font-medium text-[#B91C1C] transition hover:bg-white"
                    >
                      <FolderOpen className="h-3 w-3" />
                      <span>{t("account.changeFolderBtn")}</span>
                    </button>
                  )}
                </div>
              );
            })()}

          <div
            className="h-px"
            style={{ backgroundColor: ACCOUNT_THEME.border }}
          />

          <div className="grid grid-cols-2 gap-3.5">
            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between text-[11.5px]">
                <span style={{ color: ACCOUNT_THEME.muted }}>
                  {t("account.quotaNotes")}
                </span>
                <span className="font-semibold tabular-nums">
                  {t("account.quotaNotesValue", {
                    used: noteCount,
                    total: noteQuota,
                  })}
                </span>
              </div>
              <div className="h-1.5 overflow-hidden rounded-full bg-[#503E14]/10">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-[#EE9260] to-[#E8844E] transition-all"
                  style={{
                    width: `${Math.max(noteCount > 0 ? 4 : 0, notePct)}%`,
                  }}
                />
              </div>
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between text-[11.5px]">
                <span style={{ color: ACCOUNT_THEME.muted }}>
                  {t("account.quotaAssets")}
                </span>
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
    </>
  );
}
