import { useEffect, useState } from "react";
import { getLocale, translate, type ResolvedLocale } from "./i18n";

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
  payloadContent: string | null | undefined,
  pendingContent: string | null
): boolean {
  return (
    payloadSource === "RemotePull" &&
    typeof payloadContent === "string" &&
    pendingContent !== null &&
    pendingContent !== payloadContent
  );
}

/**
 * Builds a conflict copy title within the 120-char cross-platform title limit,
 * avoiding collisions with existing titles.
 */
export function buildLocalConflictCopyTitle(
  baseTitle: string,
  existingTitles: Iterable<string> = [],
  now: Date = new Date(),
  locale: ResolvedLocale = getLocale()
): string {
  const existingLower = new Set(
    Array.from(existingTitles, (title) => title.toLowerCase())
  );
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(
    now.getDate()
  )} ${pad(now.getHours())}${pad(now.getMinutes())}`;
  const untitled = translate(locale, "sync.untitledNote");
  const conflictLabel = translate(locale, "sync.localEditConflict");
  const conflictPrefix = translate(locale, "sync.noteConflictPrefix");
  const prefix = Array.from(baseTitle.trim() || untitled)
    .slice(0, 80)
    .join("");
  const isUsable = (candidate: string) =>
    Array.from(candidate).length <= 120 &&
    !existingLower.has(candidate.toLowerCase());

  const baseCandidate = `${prefix} (${conflictLabel} ${stamp})`;
  if (isUsable(baseCandidate)) return baseCandidate;
  for (let n = 2; n <= 99; n++) {
    const numbered = `${prefix} (${conflictLabel} ${stamp} ${n})`;
    if (isUsable(numbered)) return numbered;
  }
  const fallback = `${conflictPrefix}-${now.getTime().toString(36)}-${Math.random()
    .toString(36)
    .slice(2, 8)}`;
  return fallback;
}

/**
 * Reads a server-evaluated boolean feature flag from `SyncSnapshot.featureFlags`.
 * Defaults to `defaultValue` (false) when logged out, offline, or the flag is absent.
 */
export function isFeatureFlagEnabled(
  flags: Record<string, boolean> | null | undefined,
  key: string,
  defaultValue: boolean = false
): boolean {
  if (!flags || !Object.prototype.hasOwnProperty.call(flags, key)) {
    return defaultValue;
  }
  return Boolean(flags[key]);
}
