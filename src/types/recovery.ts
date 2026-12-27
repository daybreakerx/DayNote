export type RecoveryReason = "crashLoop" | "cliFlag" | "shiftKey";

export interface RecoverySnapshot {
  active: boolean;
  reason: RecoveryReason | null;
  consecutiveCrashes: number;
  currentVersion: string;
  crashLogPath: string;
  lastCrashExcerpt: string | null;
  notesDir: string;
  configDir: string;
  isMsix: boolean;
}
