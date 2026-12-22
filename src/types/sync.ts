export type CloudRegion = "cn" | "global";

export type SyncStatusKind =
  | "logged_out"
  | "authorizing"
  | "idle"
  | "syncing"
  | "synced"
  | "paused"
  | "expired_readonly"
  | "error";

export interface SubscriptionSummary {
  status: "trial" | "active" | "past_due" | "expired" | string;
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
  warnings: string[];
}

export interface SyncConflictItem {
  id: string;
  title: string;
  conflictFileName: string;
  reason: string;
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
  subscription: SubscriptionSummary | null;
  quota: SyncQuota | null;
  mcpEnabled: boolean;
  lastSyncedAt: string | null;
  lastError: string | null;
  preflight: SyncPreflightReport;
  preflightDismissed: boolean;
  conflicts: SyncConflictItem[];
}

export interface McpEndpoints {
  standard: string;
  gemini: string;
}

export interface McpOverviewResponse {
  mcpEnabled: boolean;
  endpoints: McpEndpoints;
}
