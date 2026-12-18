import {
  AlertTriangle,
  RotateCcw,
  Settings as SettingsIcon,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { settingsBridge } from "../lib/bridge";
import { keyboardEventToAccelerator } from "../lib/shortcutRecorder";
import {
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  MAX_DOCK_PEEK_WIDTH,
  MIN_DOCK_PEEK_WIDTH,
  type DirectorySwitchMode,
  type SettingsSnapshot,
  type ShortcutAction,
  type ShortcutRegistrationStatus,
} from "../types/settings";
import { Tooltip } from "./Tooltip";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  accent: "#E8844E",
} as const;

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-8 w-full items-center justify-center rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center rounded-lg border border-[#E7DDB0] bg-[#F5EDC0] px-2.5 text-[11px] font-medium text-[#23201A] transition hover:bg-[#EFE5B5] active:bg-[#E8DDA9] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-60";

const CARD_CLASS = "rounded-xl border p-3";
const CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.34)",
  borderColor: THEME.border,
} as const;

interface ShortcutRowConfig {
  action: ShortcutAction;
  label: string;
  statusKey: keyof ShortcutRegistrationStatus;
}

const SHORTCUT_ROWS: ShortcutRowConfig[] = [
  { action: "newNote", label: "新建便签", statusKey: "newNoteConflict" },
  { action: "showAll", label: "显示全部便签", statusKey: "showAllConflict" },
  { action: "hideAll", label: "隐藏全部便签", statusKey: "hideAllConflict" },
];

const IN_NOTE_SHORTCUT_HINTS: Array<{ label: string; keys: string }> = [
  { label: "重命名当前便签", keys: "F2 / 双击标题" },
  {
    label: "加粗 / 斜体 / 删除线",
    keys: [
      formatShortcutLabel("CmdOrCtrl+B") || "Ctrl+B",
      formatShortcutLabel("CmdOrCtrl+I") || "Ctrl+I",
      formatShortcutLabel("CmdOrCtrl+Shift+X") || "Ctrl+Shift+X",
    ].join(" / "),
  },
  {
    label: "高亮 / 行内代码 / 链接",
    keys: [
      formatShortcutLabel("CmdOrCtrl+Shift+H") || "Ctrl+Shift+H",
      formatShortcutLabel("CmdOrCtrl+E") || "Ctrl+E",
      formatShortcutLabel("CmdOrCtrl+K") || "Ctrl+K",
    ].join(" / "),
  },
  {
    label: "添加或切换待办（支持多行）",
    keys: formatShortcutLabel("CmdOrCtrl+L") || "Ctrl+L",
  },
  { label: "行首快速创建待办", keys: "[] 空格 / 【】 空格" },
  { label: "待办自动续行（空行再按退出）", keys: "Enter" },
  { label: "折叠或展开便签", keys: "双击标题栏空白处" },
];

interface PendingDirectoryChange {
  kind: "change" | "reset";
  targetDir: string;
}

interface DirectoryFeedback {
  type: "success" | "error";
  message: string;
}

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

export function SettingsWindow() {
  const [settings, setSettings] = useState<SettingsSnapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [pendingDirChange, setPendingDirChange] =
    useState<PendingDirectoryChange | null>(null);
  const [dirBusy, setDirBusy] = useState(false);
  const [dirFeedback, setDirFeedback] = useState<DirectoryFeedback | null>(
    null
  );

  const [autostartBusy, setAutostartBusy] = useState(false);
  const [autostartError, setAutostartError] = useState<string | null>(null);
  const [dockPeekDraft, setDockPeekDraft] = useState<number>(
    DEFAULT_DOCK_PEEK_WIDTH
  );
  const [dockPeekError, setDockPeekError] = useState<string | null>(null);

  const [recordingAction, setRecordingAction] =
    useState<ShortcutAction | null>(null);
  const [shortcutError, setShortcutError] = useState<{
    action: ShortcutAction;
    message: string;
  } | null>(null);
  const [appliedAction, setAppliedAction] = useState<ShortcutAction | null>(
    null
  );

  const mountedRef = useRef(true);
  const settingsRef = useRef<SettingsSnapshot | null>(null);
  const recordingActionRef = useRef<ShortcutAction | null>(null);
  const requestTokenRef = useRef(0);
  const appliedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dockPeekTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dockPeekSeqRef = useRef(0);

  const updateSettings = useCallback((next: SettingsSnapshot) => {
    settingsRef.current = next;
    setSettings(next);
    if (
      typeof next.dockPeekWidth === "number" &&
      dockPeekTimerRef.current === null
    ) {
      setDockPeekDraft(next.dockPeekWidth);
    }
  }, []);

  const closeWindow = useCallback(() => {
    fireAndForget(settingsBridge.closeWindow());
  }, []);

  const showAppliedBadge = useCallback((action: ShortcutAction) => {
    setAppliedAction(action);
    if (appliedTimerRef.current) {
      clearTimeout(appliedTimerRef.current);
    }
    appliedTimerRef.current = setTimeout(() => {
      appliedTimerRef.current = null;
      if (mountedRef.current) setAppliedAction(null);
    }, 2000);
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestTokenRef.current += 1;
      recordingActionRef.current = null;
      if (appliedTimerRef.current) {
        clearTimeout(appliedTimerRef.current);
        appliedTimerRef.current = null;
      }
      if (dockPeekTimerRef.current) {
        clearTimeout(dockPeekTimerRef.current);
        dockPeekTimerRef.current = null;
      }
    };
  }, []);

  // Subscribe first so no settings transition is missed, then fetch current snapshot.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let updatedByEvent = false;

    fireAndForget(
      Promise.resolve(
        settingsBridge.subscribeSettingsChanged((snapshot) => {
          if (!active || !snapshot) return;
          updatedByEvent = true;
          updateSettings(snapshot);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unlisten = off;
        } else {
          off();
        }
      })
    );

    fireAndForget(
      Promise.resolve(settingsBridge.getSettings()).then(
        (snapshot) => {
          if (!active || !snapshot) return;
          setLoadError(null);
          if (!updatedByEvent) updateSettings(snapshot);
        },
        (error) => {
          if (!active || updatedByEvent) return;
          setLoadError(getErrorMessage(error));
        }
      )
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, [updateSettings]);

  // Escape closes the settings window only when not recording a shortcut.
  useEffect(() => {
    if (recordingAction !== null) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeWindow();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeWindow, recordingAction]);

  // Capture shortcut keystrokes while recording.
  useEffect(() => {
    if (recordingAction === null) return;
    const action = recordingAction;

    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();

      if (event.key === "Escape") {
        requestTokenRef.current += 1;
        recordingActionRef.current = null;
        setRecordingAction(null);
        setShortcutError(null);
        return;
      }

      const result = keyboardEventToAccelerator(event);
      if (result === null) return;

      if ("error" in result) {
        requestTokenRef.current += 1;
        setShortcutError({ action, message: result.error });
        return;
      }

      const accelerator = result.accelerator;
      const token = ++requestTokenRef.current;
      setShortcutError(null);

      void (async () => {
        try {
          const availability = await settingsBridge.checkShortcutAvailability(
            action,
            accelerator
          );
          if (!mountedRef.current || token !== requestTokenRef.current) return;

          if (!availability.available) {
            recordingActionRef.current = null;
            setRecordingAction(null);
            setShortcutError({
              action,
              message:
                availability.conflictReason || "快捷键冲突，请尝试其他组合键",
            });
            return;
          }

          const current = settingsRef.current;
          if (!current) {
            recordingActionRef.current = null;
            setRecordingAction(null);
            return;
          }

          const updated = await settingsBridge.updateShortcuts({
            ...current.shortcuts,
            [action]: accelerator,
          });
          if (!mountedRef.current || token !== requestTokenRef.current) return;

          recordingActionRef.current = null;
          setRecordingAction(null);
          updateSettings(updated);
          setShortcutError(null);
          showAppliedBadge(action);
        } catch (error) {
          if (!mountedRef.current || token !== requestTokenRef.current) return;
          recordingActionRef.current = null;
          setRecordingAction(null);
          setShortcutError({ action, message: getErrorMessage(error) });
        }
      })();
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recordingAction, showAppliedBadge, updateSettings]);

  const handleStartRecording = (action: ShortcutAction) => {
    requestTokenRef.current += 1;
    recordingActionRef.current = action;
    setRecordingAction(action);
    setShortcutError(null);
    setAppliedAction(null);
    if (appliedTimerRef.current) {
      clearTimeout(appliedTimerRef.current);
      appliedTimerRef.current = null;
    }
  };

  const applyShortcutValue = useCallback(
    async (action: ShortcutAction, value: string | null) => {
      const current = settingsRef.current;
      if (!current) return;
      const token = ++requestTokenRef.current;
      try {
        const updated = await settingsBridge.updateShortcuts({
          ...current.shortcuts,
          [action]: value,
        });
        if (!mountedRef.current || token !== requestTokenRef.current) return;
        updateSettings(updated);
        setShortcutError(null);
        showAppliedBadge(action);
      } catch (error) {
        if (!mountedRef.current || token !== requestTokenRef.current) return;
        setShortcutError({ action, message: getErrorMessage(error) });
      }
    },
    [showAppliedBadge, updateSettings]
  );

  const handleClearShortcut = (action: ShortcutAction) => {
    recordingActionRef.current = null;
    setRecordingAction(null);
    setShortcutError(null);
    void applyShortcutValue(action, null);
  };

  const handleRestoreDefaultShortcut = (action: ShortcutAction) => {
    recordingActionRef.current = null;
    setRecordingAction(null);
    setShortcutError(null);
    void applyShortcutValue(action, DEFAULT_SHORTCUTS[action]);
  };

  const handlePickDirectory = async () => {
    if (dirBusy) return;
    setDirBusy(true);
    setDirFeedback(null);
    try {
      const picked = await settingsBridge.pickNotesDirectory();
      if (!mountedRef.current) return;
      if (picked) {
        setPendingDirChange({ kind: "change", targetDir: picked });
      }
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: `选择目录失败：${getErrorMessage(error)}`,
      });
    } finally {
      if (mountedRef.current) setDirBusy(false);
    }
  };

  const handleOpenNotesDirectory = async () => {
    try {
      await settingsBridge.openNotesDirectory();
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: `打开文件夹失败：${getErrorMessage(error)}`,
      });
    }
  };

  const handleRequestResetDirectory = () => {
    const current = settingsRef.current;
    if (!current || !current.isCustomNotesDir) return;
    setDirFeedback(null);
    setPendingDirChange({
      kind: "reset",
      targetDir: current.defaultNotesDir,
    });
  };

  const handleConfirmDirectoryChange = async (
    mode: DirectorySwitchMode
  ) => {
    const pending = pendingDirChange;
    if (!pending || dirBusy) return;
    setDirBusy(true);
    setDirFeedback(null);
    try {
      const updated =
        pending.kind === "reset"
          ? await settingsBridge.resetNotesDirectory(mode)
          : await settingsBridge.changeNotesDirectory(
              pending.targetDir,
              mode
            );
      if (!mountedRef.current) return;
      updateSettings(updated);
      setPendingDirChange(null);
      setDirFeedback({ type: "success", message: "存储目录已切换" });
    } catch (error) {
      if (!mountedRef.current) return;
      setDirFeedback({
        type: "error",
        message: `切换目录失败：${getErrorMessage(error)}`,
      });
    } finally {
      if (mountedRef.current) setDirBusy(false);
    }
  };

  const handleToggleAutostart = async () => {
    const current = settingsRef.current;
    if (!current || autostartBusy || !current.autostartSupported) return;
    setAutostartBusy(true);
    setAutostartError(null);
    try {
      const updated = await settingsBridge.setAutostartEnabled(
        !current.autostartEnabled
      );
      if (!mountedRef.current) return;
      updateSettings(updated);
    } catch (error) {
      if (!mountedRef.current) return;
      setAutostartError(getErrorMessage(error));
    } finally {
      if (mountedRef.current) setAutostartBusy(false);
    }
  };

  const handleOpenSystemStartupSettings = async () => {
    try {
      await settingsBridge.openSystemStartupSettings();
    } catch (error) {
      if (!mountedRef.current) return;
      setAutostartError(getErrorMessage(error));
    }
  };

  const commitDockPeekWidth = useCallback(
    async (width: number) => {
      const seq = ++dockPeekSeqRef.current;
      try {
        setDockPeekError(null);
        const updated = await settingsBridge.updateDockPeekWidth(width);
        if (!mountedRef.current || seq !== dockPeekSeqRef.current) return;
        updateSettings(updated);
      } catch (error) {
        if (!mountedRef.current || seq !== dockPeekSeqRef.current) return;
        setDockPeekError(getErrorMessage(error));
      }
    },
    [updateSettings]
  );

  const handleDockPeekInput = (nextWidth: number) => {
    setDockPeekDraft(nextWidth);
    if (dockPeekTimerRef.current) {
      clearTimeout(dockPeekTimerRef.current);
    }
    dockPeekTimerRef.current = setTimeout(() => {
      dockPeekTimerRef.current = null;
      void commitDockPeekWidth(nextWidth);
    }, 80);
  };

  return (
    <div
      className="flex h-full w-full flex-col overflow-hidden border select-none"
      style={{
        backgroundColor: THEME.background,
        color: THEME.text,
        borderColor: THEME.border,
      }}
    >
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
            <SettingsIcon
              className="h-4 w-4"
              style={{ color: THEME.accent }}
            />
          </span>
          <span
            data-tauri-drag-region
            className="truncate text-[13px] font-semibold tracking-tight"
          >
            DayNote 设置
          </span>
        </div>
        <Tooltip content="关闭" align="end">
          <button
            type="button"
            aria-label="关闭"
            onClick={closeWindow}
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10"
            style={{ color: THEME.muted }}
          >
            <X className="h-4 w-4" />
          </button>
        </Tooltip>
      </header>

      <main
        className={`flex min-h-0 flex-1 flex-col gap-3 p-3.5 ${SCROLLABLE_CLASS}`}
      >
        {!settings ? (
          <div
            className="flex min-h-0 flex-1 items-center justify-center text-xs"
            style={{ color: THEME.muted }}
          >
            {loadError ? `加载设置失败：${loadError}` : "正在加载设置…"}
          </div>
        ) : (
          <>
            {/* Data storage directory */}
            <section className={CARD_CLASS} style={CARD_STYLE}>
              <div className="text-[13px] font-semibold">数据存储目录</div>
              <p
                className="mt-0.5 text-[11px] leading-relaxed"
                style={{ color: THEME.muted }}
              >
                {"本地纯 Markdown 文件目录，可直接指向 Obsidian 仓库或云同步文件夹"}
              </p>

              {settings.envOverrideDir && (
                <div
                  className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] leading-relaxed"
                  style={{
                    backgroundColor: "rgba(232, 132, 78, 0.10)",
                    borderColor: "rgba(232, 132, 78, 0.30)",
                    color: "#8A4A24",
                  }}
                >
                  当前受环境变量 DAYNOTE_DIR 覆盖，界面修改将在取消环境变量后生效
                </div>
              )}

              <div
                className="mt-2 rounded-lg border px-2.5 py-1.5 font-mono text-[11px] break-all select-text"
                style={{
                  backgroundColor: "rgba(255, 255, 255, 0.50)",
                  borderColor: THEME.border,
                }}
              >
                {settings.notesDir}
              </div>

              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  disabled={dirBusy}
                  onClick={() => void handlePickDirectory()}
                >
                  更改目录
                </button>
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  disabled={dirBusy}
                  onClick={() => void handleOpenNotesDirectory()}
                >
                  打开文件夹
                </button>
                <button
                  type="button"
                  className={SECONDARY_BUTTON_CLASS}
                  disabled={dirBusy || !settings.isCustomNotesDir}
                  onClick={handleRequestResetDirectory}
                >
                  恢复默认
                </button>
              </div>

              {pendingDirChange && (
                <div
                  className="mt-2.5 rounded-lg border p-2.5"
                  style={{
                    backgroundColor: "rgba(232, 132, 78, 0.07)",
                    borderColor: THEME.border,
                  }}
                >
                  <div className="text-[11px] font-semibold">
                    选择目录切换方式
                  </div>
                  <div
                    className="mt-1 font-mono text-[11px] break-all"
                    style={{ color: THEME.muted }}
                  >
                    {pendingDirChange.targetDir}
                  </div>
                  <div className="mt-2 flex flex-col gap-1.5">
                    <button
                      type="button"
                      className={PRIMARY_BUTTON_CLASS}
                      disabled={dirBusy}
                      onClick={() =>
                        void handleConfirmDirectoryChange("migrate")
                      }
                    >
                      迁移现有便签到新目录
                    </button>
                    <div>
                      <button
                        type="button"
                        className={`${SECONDARY_BUTTON_CLASS} w-full`}
                        disabled={dirBusy}
                        onClick={() =>
                          void handleConfirmDirectoryChange("switchOnly")
                        }
                      >
                        仅切换目录
                      </button>
                      <p
                        className="mt-1 text-center text-[10px] leading-snug"
                        style={{ color: THEME.muted }}
                      >
                        保留旧目录文件，直接读取新目录
                      </p>
                    </div>
                    <button
                      type="button"
                      className="inline-flex h-7 w-full items-center justify-center rounded-lg px-3 text-[11px] font-medium transition hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-50"
                      style={{ color: THEME.muted }}
                      disabled={dirBusy}
                      onClick={() => setPendingDirChange(null)}
                    >
                      取消
                    </button>
                  </div>
                </div>
              )}

              {dirFeedback && (
                <div
                  className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
                  style={
                    dirFeedback.type === "success"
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
                  {dirFeedback.message}
                </div>
              )}
            </section>

            {/* Startup settings */}
            <section className={CARD_CLASS} style={CARD_STYLE}>
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <div className="text-[13px] font-semibold">开机自启动</div>
                  <p
                    className="mt-0.5 text-[11px] leading-relaxed"
                    style={{ color: THEME.muted }}
                  >
                    登录系统后自动在后台托盘运行 DayNote
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.autostartEnabled}
                  aria-label="开机自启动"
                  disabled={autostartBusy || !settings.autostartSupported}
                  onClick={() => void handleToggleAutostart()}
                  className="relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition disabled:cursor-not-allowed disabled:opacity-50"
                  style={{
                    backgroundColor: settings.autostartEnabled
                      ? THEME.accent
                      : "rgba(0, 0, 0, 0.08)",
                    borderColor: settings.autostartEnabled
                      ? THEME.accent
                      : THEME.border,
                  }}
                >
                  <span
                    className="absolute top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full bg-white shadow-sm transition-all"
                    style={{
                      left: settings.autostartEnabled
                        ? "calc(100% - 1rem)"
                        : "2px",
                    }}
                  />
                </button>
              </div>

              {settings.autostartNote && (
                <div
                  className="mt-2 rounded-lg border px-2.5 py-2"
                  style={{
                    backgroundColor: "rgba(255, 255, 255, 0.45)",
                    borderColor: THEME.border,
                  }}
                >
                  <p
                    className="text-[11px] leading-relaxed"
                    style={{ color: THEME.muted }}
                  >
                    {settings.autostartNote}
                  </p>
                  {settings.autostartMode === "msix" && (
                    <button
                      type="button"
                      className={`${SECONDARY_BUTTON_CLASS} mt-1.5`}
                      onClick={() => void handleOpenSystemStartupSettings()}
                    >
                      打开系统启动项设置
                    </button>
                  )}
                </div>
              )}

              {autostartError && (
                <div
                  className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: "rgba(220, 38, 38, 0.08)",
                    borderColor: "rgba(220, 38, 38, 0.25)",
                    color: "#B91C1C",
                  }}
                >
                  {autostartError}
                </div>
              )}
            </section>

            {/* Dock peek thickness */}
            <section className={CARD_CLASS} style={CARD_STYLE}>
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <div className="text-[13px] font-semibold">贴边隐藏粗细</div>
                  <p
                    className="mt-0.5 text-[11px] leading-relaxed"
                    style={{ color: THEME.muted }}
                  >
                    调节便签贴边隐藏后留在屏幕边缘的触发条粗细，拖动后实时生效
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <span
                    className="inline-flex h-6 min-w-[44px] items-center justify-center rounded-md border px-2 font-mono text-[11px] font-medium"
                    style={{
                      backgroundColor: "rgba(255, 255, 255, 0.55)",
                      borderColor: THEME.border,
                      color: THEME.text,
                    }}
                  >
                    {dockPeekDraft}px
                  </span>
                  {dockPeekDraft !== DEFAULT_DOCK_PEEK_WIDTH && (
                    <Tooltip content="恢复默认">
                      <button
                        type="button"
                        aria-label="恢复默认贴边粗细"
                        onClick={() => {
                          if (dockPeekTimerRef.current) {
                            clearTimeout(dockPeekTimerRef.current);
                            dockPeekTimerRef.current = null;
                          }
                          setDockPeekDraft(DEFAULT_DOCK_PEEK_WIDTH);
                          void commitDockPeekWidth(DEFAULT_DOCK_PEEK_WIDTH);
                        }}
                        className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10"
                        style={{ color: THEME.muted }}
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                      </button>
                    </Tooltip>
                  )}
                </div>
              </div>

              <div className="mt-2.5 flex items-center gap-2.5">
                <span className="text-[10px]" style={{ color: THEME.muted }}>
                  较细 ({MIN_DOCK_PEEK_WIDTH}px)
                </span>
                <input
                  type="range"
                  aria-label="贴边隐藏粗细"
                  min={MIN_DOCK_PEEK_WIDTH}
                  max={MAX_DOCK_PEEK_WIDTH}
                  step={1}
                  value={dockPeekDraft}
                  onChange={(e) => handleDockPeekInput(Number(e.target.value))}
                  className="h-1.5 flex-1 cursor-pointer accent-[#E8844E]"
                />
                <span className="text-[10px]" style={{ color: THEME.muted }}>
                  较粗 ({MAX_DOCK_PEEK_WIDTH}px)
                </span>
              </div>

              {dockPeekError && (
                <div
                  className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: "rgba(220, 38, 38, 0.08)",
                    borderColor: "rgba(220, 38, 38, 0.25)",
                    color: "#B91C1C",
                  }}
                >
                  {dockPeekError}
                </div>
              )}
            </section>

            {/* Global shortcuts */}
            <section className={CARD_CLASS} style={CARD_STYLE}>
              <div className="text-[13px] font-semibold">全局快捷键</div>
              <p
                className="mt-0.5 text-[11px] leading-relaxed"
                style={{ color: THEME.muted }}
              >
                点击输入框后按下组合键即可录制，自动检测应用内与系统快捷键冲突
              </p>

              <div className="mt-2.5 flex flex-col gap-2">
                {SHORTCUT_ROWS.map(({ action, label, statusKey }) => {
                  const value = settings.shortcuts[action];
                  const isRecording = recordingAction === action;
                  const rowError =
                    shortcutError?.action === action
                      ? shortcutError.message
                      : null;
                  const statusConflict =
                    settings.shortcutStatus?.[statusKey] ?? null;
                  const hasValue = Boolean(value);
                  const isDefault = value === DEFAULT_SHORTCUTS[action];

                  return (
                    <div
                      key={action}
                      className="rounded-lg border px-2.5 py-2"
                      style={{
                        backgroundColor: "rgba(255, 255, 255, 0.40)",
                        borderColor: isRecording
                          ? THEME.accent
                          : THEME.border,
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="shrink-0 text-xs font-medium">
                          {label}
                        </span>
                        <div className="flex min-w-0 items-center justify-end gap-1">
                          {appliedAction === action && (
                            <span className="shrink-0 rounded-full bg-emerald-100 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700">
                              已生效
                            </span>
                          )}
                          <button
                            type="button"
                            onClick={() => handleStartRecording(action)}
                            className={`inline-flex h-7 min-w-[150px] shrink items-center justify-center rounded-md border px-2.5 text-[11px] whitespace-nowrap transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 ${
                              isRecording
                                ? "font-sans font-medium"
                                : "font-mono"
                            }`}
                            style={{
                              backgroundColor: isRecording
                                ? "rgba(232, 132, 78, 0.12)"
                                : "rgba(255, 255, 255, 0.55)",
                              borderColor: isRecording
                                ? THEME.accent
                                : THEME.border,
                              color: isRecording ? THEME.accent : THEME.text,
                            }}
                          >
                            {isRecording
                              ? "请按下组合键…（Esc 取消）"
                              : formatShortcutLabel(value) || "未设置"}
                          </button>

                          {hasValue && (
                            <Tooltip content="清除快捷键">
                              <button
                                type="button"
                                aria-label="清除快捷键"
                                onClick={() => handleClearShortcut(action)}
                                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10"
                                style={{ color: THEME.muted }}
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </Tooltip>
                          )}

                          {!isDefault && (
                            <Tooltip content="恢复默认">
                              <button
                                type="button"
                                aria-label="恢复默认"
                                onClick={() =>
                                  handleRestoreDefaultShortcut(action)
                                }
                                className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition hover:bg-black/10"
                                style={{ color: THEME.muted }}
                              >
                                <RotateCcw className="h-3.5 w-3.5" />
                              </button>
                            </Tooltip>
                          )}
                        </div>
                      </div>

                      {rowError && (
                        <div
                          role="alert"
                          className="mt-1.5 flex items-start gap-1 text-[11px] font-medium text-red-600"
                        >
                          <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                          <span className="break-all">{rowError}</span>
                        </div>
                      )}

                      {statusConflict && (
                        <div className="mt-1.5 flex items-start gap-1 text-[11px] font-medium text-amber-600">
                          <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                          <span className="break-all">{statusConflict}</span>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>

              <div
                className="mt-3 border-t pt-2.5"
                style={{ borderColor: THEME.border }}
              >
                <div className="text-xs font-semibold">便签内快捷操作</div>
                <div className="mt-1.5 flex flex-col gap-1.5">
                  {IN_NOTE_SHORTCUT_HINTS.map(({ label, keys }) => (
                    <div
                      key={label}
                      className="flex items-center justify-between gap-2 text-[11px]"
                    >
                      <span style={{ color: THEME.muted }}>{label}</span>
                      <kbd
                        className="shrink-0 rounded-md border px-1.5 py-0.5 font-mono text-[10px]"
                        style={{
                          backgroundColor: "rgba(255, 255, 255, 0.55)",
                          borderColor: THEME.border,
                          color: THEME.text,
                        }}
                      >
                        {keys}
                      </kbd>
                    </div>
                  ))}
                </div>
              </div>
            </section>
          </>
        )}
      </main>
    </div>
  );
}
