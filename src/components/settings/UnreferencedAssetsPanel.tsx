import {
  Check,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  Image as ImageIcon,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { noteBridge, settingsBridge } from "../../lib/bridge";
import { getErrorMessage } from "../../lib/formatters";
import { useI18n } from "../../lib/i18n";
import {
  GHOST_BUTTON_BASE_CLASS,
  PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS,
  WARM_THEME as THEME,
} from "../../lib/uiTheme";
import type { UnreferencedAsset, UnreferencedAssetsScan } from "../../types/settings";
import { Tooltip } from "../ui/Tooltip";

const GHOST_BUTTON_CLASS = `${GHOST_BUTTON_BASE_CLASS} h-7 gap-1.5 px-2 disabled:opacity-45`;

function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  return `${mb >= 100 ? Math.round(mb) : mb.toFixed(2)} MB`;
}

function formatDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function AssetThumbnail({ relPath, alt }: { relPath: string; alt: string }) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [visible, setVisible] = useState(
    () => typeof IntersectionObserver === "undefined"
  );
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (visible || typeof IntersectionObserver === "undefined") return;
    const node = containerRef.current;
    if (!node) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setVisible(true);
          observer.disconnect();
        }
      },
      { rootMargin: "120px" }
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [visible]);

  useEffect(() => {
    if (!visible) return;
    let active = true;
    setFailed(false);
    void noteBridge.readNoteImage(relPath).then((url) => {
      if (!active) return;
      if (url) {
        setSrc(url);
      } else {
        setFailed(true);
      }
    });
    return () => {
      active = false;
    };
  }, [relPath, visible]);

  return (
    <div
      ref={containerRef}
      className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-md border"
      style={{
        backgroundColor: "rgba(255, 255, 255, 0.75)",
        borderColor: THEME.border,
      }}
    >
      {src && !failed ? (
        <img
          src={src}
          alt={alt}
          className="h-full w-full object-cover"
          onError={() => setFailed(true)}
        />
      ) : (
        <ImageIcon className="h-4 w-4" style={{ color: THEME.faint }} />
      )}
    </div>
  );
}

interface UnreferencedAssetsPanelProps {
  notesDir: string;
}

export function UnreferencedAssetsPanel({
  notesDir,
}: UnreferencedAssetsPanelProps) {
  const { t } = useI18n();
  const [scanning, setScanning] = useState(false);
  const [trashing, setTrashing] = useState(false);
  const [scan, setScan] = useState<UnreferencedAssetsScan | null>(null);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [expanded, setExpanded] = useState(true);
  const [feedback, setFeedback] = useState<{
    type: "success" | "error";
    message: string;
  } | null>(null);

  // Reset cached scan results whenever the active notes directory changes.
  useEffect(() => {
    setScan(null);
    setSelected(new Set());
    setFeedback(null);
  }, [notesDir]);

  const handleScan = useCallback(async () => {
    setScanning(true);
    setFeedback(null);
    try {
      const result = await settingsBridge.scanUnreferencedAssets();
      setScan(result);
      setSelected(new Set());
      setExpanded(result.items.length > 0);
    } catch (err) {
      setFeedback({
        type: "error",
        message: t("settings.general.assetsScanFailed", {
          error: getErrorMessage(err),
        }),
      });
    } finally {
      setScanning(false);
    }
  }, [t]);

  const toggleItem = useCallback((relPath: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(relPath)) {
        next.delete(relPath);
      } else {
        next.add(relPath);
      }
      return next;
    });
  }, []);

  const allSelected = useMemo(() => {
    if (!scan || scan.items.length === 0) return false;
    return scan.items.every((item) => selected.has(item.relPath));
  }, [scan, selected]);

  const selectedBytes = useMemo(() => {
    if (!scan) return 0;
    return scan.items.reduce(
      (sum, item) => (selected.has(item.relPath) ? sum + item.sizeBytes : sum),
      0
    );
  }, [scan, selected]);

  const handleToggleSelectAll = useCallback(() => {
    if (!scan) return;
    if (allSelected) {
      setSelected(new Set());
    } else {
      setSelected(new Set(scan.items.map((item) => item.relPath)));
    }
  }, [scan, allSelected]);

  const handleTrashSelected = useCallback(async () => {
    if (!scan || selected.size === 0) return;
    const targets = scan.items
      .filter((item) => selected.has(item.relPath))
      .map((item) => item.relPath);
    if (targets.length === 0) return;

    setTrashing(true);
    setFeedback(null);
    try {
      const res = await settingsBridge.trashUnreferencedAssets(targets);
      noteBridge.clearImageCache();
      const failedSet = new Set(res.failed);
      const remaining: UnreferencedAsset[] = scan.items.filter(
        (item) => !selected.has(item.relPath) || failedSet.has(item.relPath)
      );
      const remainingBytes = remaining.reduce(
        (sum, item) => sum + item.sizeBytes,
        0
      );
      setScan({
        ...scan,
        items: remaining,
        totalBytes: remainingBytes,
      });
      setSelected(new Set());

      if (res.failed.length > 0) {
        setFeedback({
          type: "error",
          message: t("settings.general.assetsTrashPartial", {
            deleted: res.deletedCount,
            failed: res.failed.length,
            size: formatSize(res.freedBytes),
          }),
        });
      } else {
        setFeedback({
          type: "success",
          message: t("settings.general.assetsTrashDone", {
            count: res.deletedCount,
            size: formatSize(res.freedBytes),
          }),
        });
      }
    } catch (err) {
      setFeedback({
        type: "error",
        message: t("settings.general.assetsTrashFailed", {
          error: getErrorMessage(err),
        }),
      });
    } finally {
      setTrashing(false);
    }
  }, [scan, selected, t]);

  const handleReveal = useCallback((relPath: string) => {
    void settingsBridge.revealAssetInFolder(relPath).catch(() => {});
  }, []);

  const busy = scanning || trashing;

  return (
    <div
      className="flex flex-col gap-2.5 border-t p-3.5"
      style={{ borderColor: THEME.border }}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">
            {t("settings.general.assetsCleanupTitle")}
          </div>
          <p
            className="mt-0.5 text-[11.5px] leading-relaxed"
            style={{ color: THEME.muted }}
          >
            {t("settings.general.assetsCleanupDesc")}
          </p>
        </div>
        <button
          type="button"
          className={`${SECONDARY_BUTTON_CLASS} shrink-0`}
          disabled={busy}
          onClick={() => void handleScan()}
        >
          <RefreshCw className={`h-3.5 w-3.5 ${scanning ? "animate-spin" : ""}`} />
          {scanning
            ? t("settings.general.assetsScanning")
            : scan
              ? t("settings.general.assetsRescan")
              : t("settings.general.assetsScan")}
        </button>
      </div>

      {scan && (
        <div
          className="rounded-lg border p-2.5"
          style={{
            backgroundColor: "rgba(255, 255, 255, 0.55)",
            borderColor: THEME.border,
          }}
        >
          {scan.items.length === 0 ? (
            <div className="flex flex-col gap-1">
              <div className="text-[12px] font-medium" style={{ color: "#047857" }}>
                {t("settings.general.assetsNoneFound")}
              </div>
              <div className="text-[11px]" style={{ color: THEME.muted }}>
                {t("settings.general.assetsScannedSummary", {
                  mdCount: scan.scannedMarkdownCount,
                })}
                {scan.skippedRecentCount > 0 &&
                  ` · ${t("settings.general.assetsSkippedRecent", {
                    count: scan.skippedRecentCount,
                  })}`}
              </div>
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0">
                  <div className="text-[12px] font-semibold">
                    {t("settings.general.assetsFoundSummary", {
                      count: scan.items.length,
                      size: formatSize(scan.totalBytes),
                    })}
                  </div>
                  <div className="text-[10.5px]" style={{ color: THEME.muted }}>
                    {t("settings.general.assetsScannedSummary", {
                      mdCount: scan.scannedMarkdownCount,
                    })}
                    {scan.skippedRecentCount > 0 &&
                      ` · ${t("settings.general.assetsSkippedRecent", {
                        count: scan.skippedRecentCount,
                      })}`}
                  </div>
                </div>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    className={GHOST_BUTTON_CLASS}
                    disabled={busy}
                    onClick={handleToggleSelectAll}
                  >
                    {allSelected
                      ? t("settings.general.assetsDeselectAll")
                      : t("settings.general.assetsSelectAll")}
                  </button>
                  <button
                    type="button"
                    className={GHOST_BUTTON_CLASS}
                    onClick={() => setExpanded((prev) => !prev)}
                  >
                    {expanded ? (
                      <ChevronUp className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronDown className="h-3.5 w-3.5" />
                    )}
                  </button>
                </div>
              </div>

              {expanded && (
                <div
                  className="max-h-56 space-y-1.5 overflow-y-auto pr-1 [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0]"
                >
                  {scan.items.map((item) => {
                    const checked = selected.has(item.relPath);
                    return (
                      <div
                        key={item.relPath}
                        className="flex items-center gap-2 rounded-lg border px-2 py-1.5 transition"
                        style={{
                          backgroundColor: checked
                            ? "rgba(255, 253, 242, 0.9)"
                            : "rgba(255, 255, 255, 0.45)",
                          borderColor: checked ? THEME.borderStrong : THEME.border,
                        }}
                      >
                        <button
                          type="button"
                          role="checkbox"
                          aria-checked={checked}
                          aria-label={item.fileName}
                          disabled={busy}
                          onClick={() => toggleItem(item.relPath)}
                          className="flex h-4 w-4 shrink-0 items-center justify-center rounded border transition"
                          style={{
                            backgroundColor: checked ? THEME.accent : "#FFFDF5",
                            borderColor: checked ? THEME.accent : THEME.borderStrong,
                            color: "#FFFFFF",
                          }}
                        >
                          {checked && <Check className="h-3 w-3 stroke-[2.6]" />}
                        </button>

                        <AssetThumbnail relPath={item.relPath} alt={item.fileName} />

                        <div className="min-w-0 flex-1">
                          <div className="truncate font-mono text-[11.5px] font-medium">
                            {item.fileName}
                          </div>
                          <div
                            className="text-[10.5px]"
                            style={{ color: THEME.muted }}
                          >
                            {formatSize(item.sizeBytes)} · {formatDate(item.modifiedAt)}
                          </div>
                        </div>

                        <Tooltip content={t("settings.general.assetsReveal")}>
                          <button
                            type="button"
                            aria-label={t("settings.general.assetsReveal")}
                            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/5"
                            style={{ color: THEME.muted }}
                            onClick={() => handleReveal(item.relPath)}
                          >
                            <FolderOpen className="h-3.5 w-3.5" />
                          </button>
                        </Tooltip>
                      </div>
                    );
                  })}
                </div>
              )}

              <div className="flex items-center justify-between gap-2 pt-1">
                <span className="text-[11px]" style={{ color: THEME.muted }}>
                  {t("settings.general.assetsTrashHint")}
                </span>
                <button
                  type="button"
                  className={`${PRIMARY_BUTTON_CLASS} shrink-0`}
                  disabled={busy || selected.size === 0}
                  onClick={() => void handleTrashSelected()}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  {trashing
                    ? t("settings.general.assetsTrashing")
                    : t("settings.general.assetsMoveToTrash", {
                        count: selected.size,
                        size: formatSize(selectedBytes),
                      })}
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {feedback && (
        <div
          className="rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
          style={
            feedback.type === "success"
              ? {
                  backgroundColor: "rgba(5, 150, 105, 0.10)",
                  borderColor: "rgba(5, 150, 105, 0.28)",
                  color: "#047857",
                }
              : {
                  backgroundColor: "rgba(220, 38, 38, 0.08)",
                  borderColor: "rgba(220, 38, 38, 0.25)",
                  color: "#B91C1C",
                }
          }
        >
          {feedback.message}
        </div>
      )}
    </div>
  );
}
