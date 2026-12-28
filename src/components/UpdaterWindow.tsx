import {
  AlertCircle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  Loader2,
  RotateCw,
  Store,
  X,
} from "lucide-react";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { noteBridge, updaterBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
import { selectLocalizedReleaseNotes } from "../lib/releaseNotes";
import {
  isWin10CssFrame,
  useRevealUtilityWindow,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import type { UpdateStatusPayload } from "../types/updater";
import { Tooltip } from "./Tooltip";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  accent: "#E8844E",
} as const;

const RELEASES_URL = "https://github.com/daybreakerx/DayNote/releases";

const INITIAL_STATE: UpdateStatusPayload = {
  status: "idle",
  currentVersion: "0.2.3",
};

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-lg border border-[#E7DDB0] bg-[#F5EDC0] px-3 text-xs font-medium text-[#23201A] transition hover:bg-[#EFE5B5] active:bg-[#E8DDA9] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-60";

const GHOST_BUTTON_CLASS =
  "inline-flex h-8 shrink-0 items-center justify-center rounded-lg px-2 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50";

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

function formatReleaseDate(value: string): string {
  const trimmed = value.trim();
  const datePrefix = /^\d{4}-\d{2}-\d{2}/.exec(trimmed);
  if (datePrefix) return datePrefix[0];
  const parsed = new Date(trimmed);
  if (Number.isNaN(parsed.getTime())) return trimmed;
  const year = parsed.getFullYear();
  const month = String(parsed.getMonth() + 1).padStart(2, "0");
  const day = String(parsed.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function formatMegabytes(bytes: number): string {
  const safeBytes = Number.isFinite(bytes) ? Math.max(0, bytes) : 0;
  return `${(safeBytes / (1024 * 1024)).toFixed(1)} MB`;
}

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function UpdaterWindow() {
  const { t, locale } = useI18n();
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);
  useRevealUtilityWindow(true);

  const [state, setState] = useState<UpdateStatusPayload>(INITIAL_STATE);
  const [pendingAction, setPendingAction] = useState<
    "check" | "download" | "install" | "skip" | null
  >(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const closeWindow = useCallback(() => {
    void updaterBridge.closeWindow();
  }, []);

  const runCheck = useCallback(async () => {
    setPendingAction("check");
    setState((prev) => ({
      status: "checking",
      currentVersion: prev.currentVersion,
      lastCheckedAt: prev.lastCheckedAt,
    }));
    try {
      const next = await updaterBridge.checkForUpdates();
      if (mountedRef.current) setState(next);
    } catch (error) {
      if (mountedRef.current) {
        setState((prev) => ({
          status: "error",
          currentVersion: prev.currentVersion,
          message: getErrorMessage(error),
          canRetryDownload: false,
          lastCheckedAt: prev.lastCheckedAt,
        }));
      }
    } finally {
      if (mountedRef.current) setPendingAction(null);
    }
  }, []);

  const handleDownload = useCallback(async () => {
    setPendingAction("download");
    try {
      await updaterBridge.downloadUpdate();
    } catch (error) {
      if (mountedRef.current) {
        setState((prev) => {
          if (prev.status === "error") return prev;
          return {
            status: "error",
            currentVersion: prev.currentVersion,
            message: getErrorMessage(error),
            canRetryDownload: true,
            lastCheckedAt: prev.lastCheckedAt,
          };
        });
      }
    } finally {
      if (mountedRef.current) setPendingAction(null);
    }
  }, []);

  const handleInstallReady = useCallback(async () => {
    setPendingAction("install");
    try {
      await updaterBridge.installReadyUpdate();
    } catch (error) {
      if (mountedRef.current) {
        setState((prev) => {
          if (prev.status === "error") return prev;
          return {
            status: "error",
            currentVersion: prev.currentVersion,
            message: getErrorMessage(error),
            canRetryDownload: true,
            lastCheckedAt: prev.lastCheckedAt,
          };
        });
      }
    } finally {
      if (mountedRef.current) setPendingAction(null);
    }
  }, []);

  const handleSkipVersion = useCallback(
    async (version: string) => {
      setPendingAction("skip");
      try {
        await updaterBridge.skipUpdateVersion(version);
        closeWindow();
      } catch {
        closeWindow();
      } finally {
        if (mountedRef.current) setPendingAction(null);
      }
    },
    [closeWindow]
  );

  // Subscribe first so no backend state transition is missed, then fetch the current snapshot.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    const init = async () => {
      try {
        const off = await updaterBridge.subscribeStatus((payload) => {
          if (active) setState(payload);
        });
        if (active) {
          unlisten = off;
        } else {
          off();
        }
      } catch {
        // Status events are best-effort; initial getStatus still drives the UI.
      }

      try {
        const initial = await updaterBridge.getStatus();
        if (!active) return;
        setState(initial);
        if (initial.status === "idle") {
          void runCheck();
        }
      } catch (error) {
        if (!active) return;
        setState((prev) => ({
          status: "error",
          currentVersion: prev.currentVersion,
          message: getErrorMessage(error),
          canRetryDownload: false,
          lastCheckedAt: prev.lastCheckedAt,
        }));
      }
    };

    void init();

    return () => {
      active = false;
      unlisten?.();
    };
  }, [runCheck]);

  // Only lock closing while installation & restart are actively running; downloading continues in background.
  const isLocked = state.status === "installing";

  useEffect(() => {
    if (isLocked) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeWindow();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeWindow, isLocked]);

  let content: ReactNode;

  switch (state.status) {
    case "idle":
    case "checking": {
      content = (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-center">
          <Loader2
            className="h-8 w-8 animate-spin"
            style={{ color: THEME.accent }}
          />
          <div className="space-y-1">
            <p className="text-sm font-semibold">{t("updater.checkingTitle")}</p>
            <p className="text-xs" style={{ color: THEME.muted }}>
              {t("updater.checkingDesc")}
            </p>
          </div>
        </div>
      );
      break;
    }

    case "upToDate": {
      content = (
        <>
          <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-center">
            <div
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full"
              style={{ backgroundColor: "rgba(232, 132, 78, 0.13)" }}
            >
              <CheckCircle2
                className="h-6 w-6"
                style={{ color: THEME.accent }}
              />
            </div>
            <div className="space-y-1">
              <p className="text-sm font-semibold">{t("updater.upToDateTitle")}</p>
              <p className="text-xs" style={{ color: THEME.muted }}>
                {t("updater.upToDateDesc", { version: state.currentVersion })}
              </p>
            </div>
          </div>
          <div className="mt-3 flex shrink-0 items-center gap-2">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={() => void runCheck()}
            >
              {t("updater.recheck")}
            </button>
            <button
              type="button"
              className={PRIMARY_BUTTON_CLASS}
              onClick={closeWindow}
            >
              {t("common.close")}
            </button>
          </div>
        </>
      );
      break;
    }

    case "storeManaged": {
      content = (
        <>
          <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-2 text-center">
            <div
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full"
              style={{ backgroundColor: "rgba(232, 132, 78, 0.13)" }}
            >
              <Store className="h-6 w-6" style={{ color: THEME.accent }} />
            </div>
            <div className="space-y-1">
              <p className="text-sm font-semibold">{t("updater.msixTitle")}</p>
              <p className="text-xs leading-relaxed" style={{ color: THEME.muted }}>
                {t("updater.msixDesc", { version: state.currentVersion })}
              </p>
            </div>
          </div>
          <div className="mt-3 flex shrink-0 items-center gap-2">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              onClick={closeWindow}
            >
              {t("common.close")}
            </button>
            <button
              type="button"
              className={PRIMARY_BUTTON_CLASS}
              onClick={() => void updaterBridge.openStorePage()}
            >
              {t("updater.openStore")}
            </button>
          </div>
        </>
      );
      break;
    }

    case "available": {
      const releaseDate = state.date ? formatReleaseDate(state.date) : null;
      const localizedNotes = selectLocalizedReleaseNotes(state.body, locale);
      const releaseNotes = localizedNotes || t("updater.defaultNotes");
      content = (
        <>
          <div className="shrink-0 space-y-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h1 className="text-[15px] font-semibold tracking-tight">
                {t("updater.availableTitle")}
              </h1>
              <span
                className="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
                style={{
                  backgroundColor: "rgba(232, 132, 78, 0.14)",
                  color: THEME.accent,
                }}
              >
                v{state.currentVersion} → v{state.version}
              </span>
            </div>
            {releaseDate && (
              <p className="text-[11px]" style={{ color: THEME.muted }}>
                {t("updater.releaseDate", { date: releaseDate })}
              </p>
            )}
          </div>
          <div
            className={`mt-2.5 min-h-0 flex-1 whitespace-pre-wrap rounded-lg border p-2.5 text-xs leading-relaxed ${SCROLLABLE_CLASS}`}
            style={{
              backgroundColor: "rgba(255, 255, 255, 0.38)",
              borderColor: THEME.border,
            }}
          >
            {releaseNotes}
          </div>
          <div className="mt-3 flex shrink-0 items-center gap-2">
            <button
              type="button"
              className={GHOST_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={() => void handleSkipVersion(state.version)}
            >
              {t("updater.skipVersion")}
            </button>
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={closeWindow}
            >
              {t("updater.later")}
            </button>
            <button
              type="button"
              className={PRIMARY_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={() => void handleDownload()}
            >
              <Download className="h-3.5 w-3.5 shrink-0" />
              <span>{t("updater.downloadNow")}</span>
            </button>
          </div>
        </>
      );
      break;
    }

    case "downloading": {
      const total = state.total;
      const hasTotal = total !== null && total > 0;
      const percent = hasTotal
        ? Math.min(
            100,
            Math.max(0, Math.round((state.downloaded / total) * 100))
          )
        : null;
      const progressText = hasTotal
        ? t("updater.downloadedTotal", {
            downloaded: formatMegabytes(state.downloaded),
            total: formatMegabytes(total),
          })
        : t("updater.downloadedOnly", {
            downloaded: formatMegabytes(state.downloaded),
          });
      content = (
        <>
          <div className="flex min-h-0 flex-1 flex-col justify-center gap-3">
            <div className="flex items-center gap-2">
              <Download
                className="h-4 w-4 shrink-0"
                style={{ color: THEME.accent }}
              />
              <h1 className="text-sm font-semibold">
                {t("updater.downloadingTitle")}
              </h1>
            </div>
            <div className="space-y-1.5">
              <div
                className="flex items-center justify-between gap-2 text-[11px]"
                style={{ color: THEME.muted }}
              >
                <span>v{state.version}</span>
                {percent !== null && (
                  <span
                    className="font-semibold tabular-nums"
                    style={{ color: THEME.accent }}
                  >
                    {percent}%
                  </span>
                )}
              </div>
              <div
                role="progressbar"
                aria-label={t("updater.downloadingAria")}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={percent ?? undefined}
                className="relative h-2 w-full overflow-hidden rounded-full"
                style={{ backgroundColor: THEME.border }}
              >
                {percent !== null ? (
                  <div
                    className="h-full rounded-full transition-[width] duration-300 ease-out"
                    style={{
                      width: `${percent}%`,
                      backgroundColor: THEME.accent,
                    }}
                  />
                ) : (
                  <div
                    className="h-full w-1/3 rounded-full"
                    style={{
                      backgroundColor: THEME.accent,
                      animation:
                        "daynote-updater-indeterminate 1.4s ease-in-out infinite",
                    }}
                  />
                )}
              </div>
              <p
                className="text-[11px] tabular-nums"
                style={{ color: THEME.muted }}
              >
                {progressText}
              </p>
            </div>
            <p
              className="text-xs leading-relaxed"
              style={{ color: THEME.muted }}
            >
              {t("updater.downloadingBgHint")}
            </p>
          </div>
          <div className="mt-3 flex shrink-0 items-center justify-end">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              onClick={closeWindow}
            >
              {t("updater.downloadInBackground")}
            </button>
          </div>
        </>
      );
      break;
    }

    case "readyToInstall": {
      const localizedNotes = selectLocalizedReleaseNotes(state.body, locale);
      const releaseNotes = localizedNotes || t("updater.defaultNotes");
      content = (
        <>
          <div className="shrink-0 space-y-1.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <CheckCircle2
                  className="h-4 w-4 shrink-0"
                  style={{ color: "#2F6F4E" }}
                />
                <h1 className="text-[15px] font-semibold tracking-tight">
                  {t("updater.readyTitle")}
                </h1>
              </div>
              <span
                className="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
                style={{
                  backgroundColor: "rgba(47, 111, 78, 0.12)",
                  color: "#2F6F4E",
                }}
              >
                v{state.currentVersion} → v{state.version}
              </span>
            </div>
            <p className="text-[11.5px] leading-relaxed" style={{ color: THEME.muted }}>
              {t("updater.readyDesc")}
            </p>
          </div>
          <div
            className={`mt-2.5 min-h-0 flex-1 whitespace-pre-wrap rounded-lg border p-2.5 text-xs leading-relaxed ${SCROLLABLE_CLASS}`}
            style={{
              backgroundColor: "rgba(255, 255, 255, 0.38)",
              borderColor: THEME.border,
            }}
          >
            {releaseNotes}
          </div>
          <div className="mt-3 flex shrink-0 items-center gap-2">
            <button
              type="button"
              className={SECONDARY_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={closeWindow}
            >
              {t("updater.later")}
            </button>
            <button
              type="button"
              className={PRIMARY_BUTTON_CLASS}
              disabled={pendingAction !== null}
              onClick={() => void handleInstallReady()}
            >
              <RotateCw className="h-3.5 w-3.5 shrink-0" />
              <span>{t("updater.restartAndInstall")}</span>
            </button>
          </div>
        </>
      );
      break;
    }

    case "installing": {
      content = (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-center">
          <Loader2
            className="h-8 w-8 animate-spin"
            style={{ color: THEME.accent }}
          />
          <div className="space-y-1">
            <p className="text-sm font-semibold">{t("updater.installingTitle")}</p>
            <p className="text-xs" style={{ color: THEME.muted }}>
              {t("updater.installingDesc")}
            </p>
          </div>
        </div>
      );
      break;
    }

    case "error": {
      const canRetryDownload = Boolean(state.canRetryDownload);
      content = (
        <>
          <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-center">
            <div
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full"
              style={{ backgroundColor: "rgba(232, 132, 78, 0.13)" }}
            >
              <AlertCircle
                className="h-6 w-6"
                style={{ color: THEME.accent }}
              />
            </div>
            <p className="text-sm font-semibold">
              {canRetryDownload
                ? t("updater.downloadErrorTitle")
                : t("updater.errorTitle")}
            </p>
            <div
              className={`max-h-24 w-full whitespace-pre-wrap break-words rounded-lg border px-2.5 py-2 text-left text-[11px] leading-relaxed ${SCROLLABLE_CLASS}`}
              style={{
                backgroundColor: "rgba(255, 255, 255, 0.38)",
                borderColor: THEME.border,
                color: THEME.muted,
              }}
            >
              {state.message}
            </div>
          </div>
          <div className="mt-3 flex shrink-0 items-center gap-2">
            {canRetryDownload ? (
              <>
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  disabled={pendingAction !== null}
                  onClick={() => void runCheck()}
                >
                  {t("updater.recheck")}
                </button>
                <button
                  type="button"
                  className={PRIMARY_BUTTON_CLASS}
                  disabled={pendingAction !== null}
                  onClick={() => void handleDownload()}
                >
                  <Download className="h-3.5 w-3.5 shrink-0" />
                  <span>{t("updater.retryDownload")}</span>
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  onClick={() => void noteBridge.openExternalUrl(RELEASES_URL)}
                >
                  {t("updater.openReleases")}
                </button>
                <button
                  type="button"
                  className={PRIMARY_BUTTON_CLASS}
                  disabled={pendingAction !== null}
                  onClick={() => void runCheck()}
                >
                  {t("updater.retryCheck")}
                </button>
              </>
            )}
          </div>
        </>
      );
      break;
    }
  }

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`flex h-full w-full select-none flex-col overflow-hidden border ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: THEME.background,
          color: THEME.text,
          borderColor: THEME.border,
        }}
      >
        <style>{`@keyframes daynote-updater-indeterminate {
        0% { transform: translateX(-120%); }
        100% { transform: translateX(320%); }
      }`}</style>
        <header
          data-tauri-drag-region
          className="flex h-10 shrink-0 items-center justify-between border-b px-3"
          style={{
            backgroundColor: THEME.header,
            borderColor: THEME.border,
          }}
        >
          <div
            data-tauri-drag-region
            className="flex min-w-0 items-center gap-2"
          >
            <span
              data-tauri-drag-region
              className="flex h-5 w-5 shrink-0 items-center justify-center"
            >
              <ArrowUpCircle
                className="h-4 w-4"
                style={{ color: THEME.accent }}
              />
            </span>
            <span
              data-tauri-drag-region
              className="truncate text-[13px] font-semibold tracking-tight"
            >
              {t("updater.windowTitle")}
            </span>
            <span
              data-tauri-drag-region
              className="shrink-0 rounded-full px-1.5 py-0.5 text-[10px] font-medium leading-none"
              style={{
                backgroundColor: "rgba(232, 132, 78, 0.14)",
                color: THEME.accent,
              }}
            >
              v{state.currentVersion}
            </span>
          </div>
          <Tooltip content={t("common.close")} align="end" disabled={isLocked}>
            <button
              type="button"
              aria-label={t("common.close")}
              disabled={isLocked}
              onClick={closeWindow}
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition enabled:hover:bg-black/10 disabled:cursor-not-allowed disabled:opacity-35"
              style={{ color: THEME.muted }}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>
        </header>

        <main className="flex min-h-0 flex-1 flex-col p-4">{content}</main>
      </div>
    </Win10FrameWrapper>
  );
}
