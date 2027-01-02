export function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function fireAndForget(result: Promise<unknown> | undefined): void {
  void Promise.resolve(result).catch(() => {});
}

export function formatBytes(bytes: number, zeroFallback = "0 MB"): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return zeroFallback;
  const gb = 1024 * 1024 * 1024;
  const mb = 1024 * 1024;
  if (bytes >= gb) {
    return `${(bytes / gb).toFixed(bytes % gb === 0 ? 0 : 1)} GB`;
  }
  return `${Math.max(1, Math.round(bytes / mb))} MB`;
}

export function formatMegabytes(bytes: number): string {
  const safeBytes = Number.isFinite(bytes) ? Math.max(0, bytes) : 0;
  return `${(safeBytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatDateOnly(iso: string | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;
}
