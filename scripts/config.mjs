/**
 * DayNote 单仓同步配置（scripts/make-bundle.mjs 与 scripts/sync.mjs 共用）。
 */
export const DISPLAY_NAME = "DayNote";
export const PROJECT_SLUG = "daynote";
export const BRIDGE_DIR_NAME = "daynote-sync-bridge";
export const DEFAULT_BRANCH = "main";
export const NEXT_STEPS = [
  "检查   pnpm check",
  "开发   pnpm tauri dev",
  "构建   pnpm tauri build",
];

// 本地 → 云端分卷阈值与单卷大小（避开 Gemini 从 Google Drive 下载 10 MB 上限）
export const CLOUD_SPLIT_THRESHOLD_BYTES = 9 * 1024 * 1024;
export const CLOUD_PART_BYTES = 8 * 1024 * 1024;
