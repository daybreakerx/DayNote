export type CloudRegion = "cn" | "global";

export type SyncStatusKind =
  | "logged_out"
  | "auth_expired"
  | "authorizing"
  | "idle"
  | "syncing"
  | "synced"
  | "paused"
  | "expired_readonly"
  | "deletion_pending"
  | "error";

export interface SubscriptionSummary {
  status: "trial" | "active" | "canceled" | "past_due" | "expired" | string;
  planCode: string;
  provider: string;
  storageQuotaBytes: number;
  noteQuotaCount: number;
  currentPeriodEnd: string;
  writable: boolean;
}

export interface SyncQuota {
  storageUsedBytes: number;
  storageQuotaBytes: number;
  noteCount: number;
  noteQuotaCount: number;
}

export interface SyncPreflightReport {
  hasWarnings: boolean;
  hasObsidianDir: boolean;
  hasGitDir: boolean;
  extraSubdirCount: number;
  topLevelMdCount: number;
  cloudDriveProvider?: string | null;
  warnings: string[];
}

export interface SyncConflictItem {
  id: string;
  title: string;
  conflictFileName: string;
  reason: string;
  createdAt: string;
}

export interface SyncWarningItem {
  id: string;
  noteId: string | null;
  title: string;
  reason: string;
  source?: "pull" | "push";
  createdAt: string;
}

export interface SyncSnapshot {
  status: SyncStatusKind;
  region: CloudRegion;
  cloudOrigin: string;
  loggedIn: boolean;
  syncEnabled: boolean;
  accountId: string | null;
  email: string | null;
  displayName: string | null;
  /** 头像地址（HMAC 签名，约 6 小时有效期）；未设置头像或尚未拉取时为 null。 */
  avatarUrl: string | null;
  /** 账号注册时间（ISO 8601）；尚未拉取时为 null。 */
  createdAt: string | null;
  /** 注销冷静期的计划清除时间（ISO 8601）；未申请注销或云端未返回时为 null。 */
  deletionScheduledAt: string | null;
  /**
   * 账号是否处于注销冷静期。
   * 与 `deletionScheduledAt` 分开：云端返回 `ACCOUNT_DELETION_PENDING` 时
   * 计划清除时间是可选的，缺少时间不代表不在冷静期。
   */
  deletionPending: boolean;
  /** 被动掉登录发生时间（ISO 8601），用于前端生成稳定的静默键。 */
  authExpiredAt?: string | null;
  /** 用户点击「不再提示」后持久化的告警静默键。 */
  dismissedAlertKey?: string | null;
  subscription: SubscriptionSummary | null;
  quota: SyncQuota | null;
  mcpEnabled: boolean;
  lastSyncedAt: string | null;
  lastError: string | null;
  preflight: SyncPreflightReport;
  preflightDismissed: boolean;
  conflicts: SyncConflictItem[];
  warnings?: SyncWarningItem[];
  featureFlags?: Record<string, boolean>;
}

export interface McpEndpoints {
  standard: string;
  gemini: string;
}

export interface McpOverviewResponse {
  mcpEnabled: boolean;
  endpoints: McpEndpoints;
}
