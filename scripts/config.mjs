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
