import {
  AlertTriangle,
  Cloud,
  ExternalLink,
  RefreshCw,
  ShieldAlert,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { noteBridge, syncBridge } from "../lib/bridge";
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

function formatSyncTime(iso: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - d.getTime()) / 1000));
  if (diffSec < 60) return "刚刚";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)} 分钟前`;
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

function planLabel(planCode: string | undefined, status: string | undefined): string {
  if (status === "expired") return "订阅已到期";
  if (status === "trial") return "7 天试用";
  if (status === "past_due") return "宽限期";
  switch (planCode) {
    case "pro_monthly":
      return "Pro 月付";
    case "pro_quarterly":
      return "Pro 季付";
    case "pro_yearly":
    case "pro_yearly_earlybird":
      return "Pro 年付";
    default:
      return "Pro";
  }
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
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [avatarFailed, setAvatarFailed] = useState(false);
  const showSyncSpinner = useDelayedSyncing(sync?.status === "syncing");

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
        正在加载账号状态…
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
    const selectRegion = (region: CloudRegion) => {
      if (authorizing || busy || sync.region === region) return;
      void runAction(() => syncBridge.setRegion(region));
    };

    return (
      <div>
        <div className={GROUP_TITLE_CLASS}>DayNote 账号</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div className="flex flex-col gap-3 p-3.5">
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="text-[13px] font-semibold">
                  当前处于纯本地离线模式
                </div>
                <p
                  className="mt-1 text-[11.5px] leading-relaxed"
                  style={{ color: THEME.muted }}
                >
                  所有便签均以纯净 Markdown 保存在本地目录，未登录时不发起任何网络请求。登录后可开启多端增量同步、Web 工作台与个人云端 MCP。
                </p>
              </div>
              <span className="shrink-0 rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                离线
              </span>
            </div>

            <div className="h-px" style={{ backgroundColor: THEME.border }} />

            <div>
              <div className="mb-1.5 text-[12px] font-semibold">
                服务区（登录前可切换）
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
                    中国大陆 (CN)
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
                    海外 (Global)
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
                  <span>已在系统浏览器打开登录页，等待授权回调…</span>
                </span>
                <button
                  type="button"
                  className={GHOST_BUTTON_CLASS}
                  onClick={() => void runAction(() => syncBridge.cancelLogin())}
                >
                  取消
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
                  <span>登录 DayNote 账号</span>
                </button>
                <span className="text-[11px]" style={{ color: THEME.faint }}>
                  将通过系统浏览器安全授权（PKCE）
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

        <div className={GROUP_TITLE_CLASS}>云同步</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div
            className="p-3.5 text-[11.5px] leading-relaxed"
            style={{ color: THEME.muted }}
          >
            登录后可开启当前目录的单目录增量云同步，支持剪贴板图片自动 WebP 压缩去重与离线冲突副本保护。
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
  const accountTitle = sync.displayName || sync.email || sync.accountId || "DayNote 账号";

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
      <div className={GROUP_TITLE_CLASS}>账号与订阅</div>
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
                  <strong>该账号已申请注销，正处于 7 天冷静期。</strong>{" "}
                  云同步已暂停，本地 <code>.md</code> 文件不受影响。
                  {deletionScheduledLabel && (
                    <>
                      {" "}
                      计划清除时间：<strong>{deletionScheduledLabel}</strong>。
                    </>
                  )}{" "}
                  到期后账号与云端数据将被永久删除。
                </div>
              </div>
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => handleOpenExternal("/?tab=account")}
                >
                  <span>前往网页端撤销注销</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() => handleOpenExternal("/?tab=account")}
                >
                  <span>导出数据</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-6 px-2 text-[11px]`}
                  disabled={busy || isSyncing}
                  onClick={() => void runAction(() => syncBridge.syncNow())}
                >
                  已撤销？重新检查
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
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="truncate text-[13px] font-semibold">
                  {accountTitle}
                </span>
                <span
                  className={`rounded-full px-2 py-0.5 text-[10.5px] font-semibold ${
                    isExpired
                      ? "bg-[#503E14]/[0.08] text-[#7A725A]"
                      : "bg-emerald-600/10 text-emerald-700"
                  }`}
                >
                  {planLabel(sync.subscription?.planCode, sync.subscription?.status)}
                </span>
              </div>
              <Tooltip
                content={sync.accountId ?? ""}
                disabled={!sync.accountId}
                align="start"
                wrapperClassName="mt-0.5 max-w-full min-w-0"
              >
                <span
                  className="block min-w-0 max-w-full truncate text-[11px]"
                  style={{ color: THEME.muted }}
                >
                  {sync.email ? `${sync.email} · ` : ""}
                  Account ID：{sync.accountId ?? "—"}
                </span>
              </Tooltip>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: THEME.muted }}
              >
                服务区：{sync.region === "cn" ? "中国大陆 (CN)" : "海外 (Global)"}
                {sync.subscription?.currentPeriodEnd && (
                  <>
                    {" · "}
                    {isExpired ? "已于 " : "有效期至 "}
                    {formatDateOnly(sync.subscription.currentPeriodEnd)}
                    {isExpired ? " 到期" : ""}
                  </>
                )}
              </div>
            </div>
            <Tooltip content="管理账号 / 修改头像与安全设置" align="end">
              <button
                type="button"
                className={SECONDARY_BUTTON_CLASS}
                onClick={() => handleOpenExternal("/?tab=account")}
              >
                <span>管理账号</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </Tooltip>
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              onClick={() => handleOpenExternal("/")}
            >
              <span>网页端</span>
              <ExternalLink className="h-3 w-3" />
            </button>
            <button
              type="button"
              disabled={busy}
              className={`${GHOST_BUTTON_CLASS} hover:!bg-red-500/10 hover:!text-red-600`}
              onClick={() => void runAction(() => syncBridge.logout())}
            >
              退出
            </button>
          </div>

          {isExpired && (
            <div
              className="rounded-lg border px-2.5 py-2 text-[11.5px] leading-relaxed"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.06)",
                borderColor: "rgba(220, 38, 38, 0.22)",
                color: "#991B1B",
              }}
            >
              <div>
                <strong>订阅已到期，已自动降级为纯本地离线保存。</strong>{" "}
                本地 <code>.md</code> 文件与同步基线均完整保留；续费后将无缝恢复增量同步。
              </div>
              <button
                type="button"
                className={`${PRIMARY_BUTTON_CLASS} mt-2 h-6 px-2.5 text-[11px]`}
                onClick={() => handleOpenExternal("/?tab=billing")}
              >
                <span>前往网页端续费</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </div>
          )}
        </div>
      </section>

      <div className={GROUP_TITLE_CLASS}>云同步</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-[13px] font-semibold">自动云同步</span>
                {isDeletionPending ? (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    已暂停（注销冷静期）
                  </span>
                ) : isExpired ? (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    已暂停（本地离线）
                  </span>
                ) : showSyncSpinner ? (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#E8844E]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#9A4A1C]">
                    <RefreshCw className="h-2.5 w-2.5 animate-spin" />
                    同步中
                  </span>
                ) : sync.conflicts.length > 0 ? (
                  <span className="rounded-full bg-[#E8844E]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#9A4A1C]">
                    已同步 · {sync.conflicts.length} 项冲突
                  </span>
                ) : sync.syncEnabled ? (
                  <span className="rounded-full bg-emerald-600/10 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-700">
                    已同步
                    {sync.lastSyncedAt ? ` · ${formatSyncTime(sync.lastSyncedAt)}` : ""}
                  </span>
                ) : (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    已暂停
                  </span>
                )}
              </div>
              <div
                className="mt-0.5 text-[11px]"
                style={{ color: THEME.muted }}
              >
                仅同步当前数据目录顶层 <code>*.md</code> 与引用图片
              </div>
            </div>

            <div className="flex shrink-0 items-center gap-2">
              {!isExpired && (
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  disabled={busy || isSyncing || !sync.syncEnabled}
                  onClick={() => void runAction(() => syncBridge.syncNow())}
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${showSyncSpinner ? "animate-spin" : ""}`}
                  />
                  <span>
                    {isSyncing
                      ? "同步中…"
                      : isDeletionPending
                        ? "重新检查"
                        : "立即同步"}
                  </span>
                </button>
              )}
              <button
                type="button"
                role="switch"
                aria-checked={
                  sync.syncEnabled && !isExpired && !isDeletionPending
                }
                aria-label="自动云同步"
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
                  <span>当前目录包含不会同步的内容</span>
                </span>
                <button
                  type="button"
                  aria-label="关闭提醒"
                  className="grid h-5 w-5 shrink-0 place-items-center rounded hover:bg-black/10"
                  onClick={() =>
                    void runAction(() => syncBridge.dismissPreflight())
                  }
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
              <ul className="mt-1 list-disc pl-4 text-[11px] leading-relaxed">
                {sync.preflight.warnings.map((w, idx) => (
                  <li key={idx}>{w}</li>
                ))}
              </ul>
              <div className="mt-2 flex items-center gap-2">
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={onNavigateGeneral}
                >
                  前往「常规」切换目录
                </button>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-6 px-2 text-[11px]`}
                  onClick={() =>
                    void runAction(() => syncBridge.dismissPreflight())
                  }
                >
                  知道了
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
                    已保留 {sync.conflicts.length} 个冲突副本，未覆盖本地内容
                  </span>
                </span>
                <button
                  type="button"
                  className={`${GHOST_BUTTON_CLASS} h-5 px-1.5 text-[11px]`}
                  onClick={() =>
                    void runAction(() => syncBridge.dismissConflicts())
                  }
                >
                  知道了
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
                <span style={{ color: THEME.muted }}>纯文本便签</span>
                <span className="font-semibold tabular-nums">
                  {noteCount} / {noteQuota} 篇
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
                <span style={{ color: THEME.muted }}>图片附件空间</span>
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
