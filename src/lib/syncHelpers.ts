import { useEffect, useState } from "react";

/** Minimum sync duration before rendering an active spinning indicator (ms). */
export const SYNC_SPINNER_DELAY_MS = 700;

/**
 * Delays showing a spinning sync indicator until `isSyncing` has remained true
 * for at least `delayMs` (default 700ms). Fast syncs complete silently without
 * toolbar / tray flicker, and timers are always cleaned up on state change or unmount.
 */
export function useDelayedSyncing(
  isSyncing: boolean,
  delayMs: number = SYNC_SPINNER_DELAY_MS
): boolean {
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    if (!isSyncing) {
      setVisible(false);
      return;
    }
    const timer = setTimeout(() => {
      setVisible(true);
    }, delayMs);
    return () => {
      clearTimeout(timer);
    };
  }, [isSyncing, delayMs]);

  return visible;
}

/**
 * Determines whether a `RemotePull` note-updated event collided with an unsaved
 * local editor buffer for the same note. When true, the editor must NOT overwrite
 * the remote file or silently discard the buffer — it must save the unsaved buffer
 * as a conflict copy and reload the remote view.
 */
export function shouldCreateRemotePullConflictCopy(
  payloadSource: string | undefined,
  hasPendingLocalSave: boolean,
  pendingNoteId: string | null,
  payloadNoteId: string
): boolean {
  return (
    payloadSource === "RemotePull" &&
    hasPendingLocalSave &&
    pendingNoteId === payloadNoteId
  );
}

/** Builds a clean conflict copy title for unsaved local editor buffers. */
export function buildLocalConflictCopyTitle(baseTitle: string): string {
  const trimmed = baseTitle.trim() || "未命名便签";
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(
    now.getDate()
  )} ${pad(now.getHours())}${pad(now.getMinutes())}`;
  return `${trimmed} (本地编辑冲突 ${stamp})`;
}
