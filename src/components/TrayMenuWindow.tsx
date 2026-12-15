import {
  ArrowUpCircle,
  Eye,
  EyeOff,
  Plus,
  Power,
  Settings,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { trayBridge } from "../lib/bridge";
import { NOTE_THEMES } from "../types/note";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type TraySnapshot,
} from "../types/settings";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  accent: "#E8844E",
} as const;

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-1 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

interface MenuRowProps {
  icon: LucideIcon;
  label: string;
  shortcutLabel?: string;
  onClick: () => void;
  danger?: boolean;
}

function MenuRow({
  icon: Icon,
  label,
  shortcutLabel,
  onClick,
  danger = false,
}: MenuRowProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex w-full shrink-0 items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[13px] font-medium transition-colors ${
        danger
          ? "hover:bg-red-500/10 hover:text-red-600"
          : "hover:bg-[#F1E7B2]"
      }`}
    >
      <Icon
        className={
          danger ? "h-4 w-4 shrink-0" : "h-4 w-4 shrink-0 text-[#7A725A]"
        }
      />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {shortcutLabel && (
        <kbd
          className="shrink-0 rounded-md border px-1.5 py-0.5 font-mono text-[10px] font-medium leading-none"
          style={{
            backgroundColor: THEME.header,
            borderColor: THEME.border,
            color: THEME.muted,
          }}
        >
          {shortcutLabel}
        </kbd>
      )}
    </button>
  );
}

function MenuDivider() {
  return <div className="my-1 h-px shrink-0 bg-[#E7DDB0]" />;
}

export function TrayMenuWindow() {
  const [snapshot, setSnapshot] = useState<TraySnapshot | null>(null);
  const [hoveredHiddenId, setHoveredHiddenId] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let refreshedByEvent = false;

    fireAndForget(
      Promise.resolve(
        trayBridge.subscribeRefresh((next) => {
          if (!active || !next) return;
          refreshedByEvent = true;
          setSnapshot(next);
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
      Promise.resolve(trayBridge.getSnapshot()).then((next) => {
        if (active && next && !refreshedByEvent) setSnapshot(next);
      })
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      fireAndForget(trayBridge.hideTrayMenu());
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const shortcuts = snapshot?.shortcuts ?? DEFAULT_SHORTCUTS;
  const hiddenNotes = useMemo(
    () => snapshot?.hiddenNotes ?? [],
    [snapshot?.hiddenNotes]
  );
  const hoveredHidden = useMemo(
    () =>
      hoveredHiddenId
        ? hiddenNotes.find((item) => item.id === hoveredHiddenId) ?? null
        : null,
    [hiddenNotes, hoveredHiddenId]
  );

  return (
    <div
      className="flex h-screen max-h-full w-screen max-w-full flex-col overflow-hidden rounded-xl border p-1.5 select-none"
      style={{
        backgroundColor: THEME.background,
        color: THEME.text,
        borderColor: THEME.border,
      }}
    >
      <div className="flex min-h-0 flex-1 flex-col">
        <MenuRow
          icon={Plus}
          label="新建便签"
          shortcutLabel={formatShortcutLabel(shortcuts.newNote)}
          onClick={() => void trayBridge.createNewNote()}
        />
        <MenuRow
          icon={Eye}
          label="显示全部便签"
          shortcutLabel={formatShortcutLabel(shortcuts.showAll)}
          onClick={() => void trayBridge.showAllNotes()}
        />
        <MenuRow
          icon={EyeOff}
          label="隐藏全部便签"
          shortcutLabel={formatShortcutLabel(shortcuts.hideAll)}
          onClick={() => void trayBridge.hideAllNotes()}
        />

        {hiddenNotes.length > 0 && (
          <>
            <MenuDivider />
            <div className="flex min-h-0 flex-1 flex-col">
              <div
                className="shrink-0 px-2.5 py-1 text-[11px] font-medium"
                style={{ color: THEME.muted }}
              >
                已隐藏便签 ({hiddenNotes.length})
              </div>
              <div
                onMouseLeave={() => setHoveredHiddenId(null)}
                className={`min-h-0 max-h-[168px] flex-1 ${SCROLLABLE_CLASS}`}
              >
                {hiddenNotes.map((item) => {
                  const isHovered = hoveredHiddenId === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => {
                        setHoveredHiddenId(null);
                        void trayBridge.restoreNote(item.id);
                      }}
                      onMouseEnter={() => setHoveredHiddenId(item.id)}
                      className={`group flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors ${
                        isHovered ? "bg-[#F1E7B2]" : "hover:bg-[#F1E7B2]"
                      }`}
                    >
                      <span
                        className="h-2.5 w-2.5 shrink-0 rounded-full border border-black/10"
                        style={{
                          backgroundColor:
                            NOTE_THEMES[item.color]?.swatch ??
                            NOTE_THEMES.yellow.swatch,
                        }}
                      />
                      <span className="min-w-0 flex-1 truncate">
                        {item.title}
                      </span>
                      <span
                        className={`shrink-0 text-[10px] font-medium transition-opacity ${
                          isHovered
                            ? "opacity-100"
                            : "opacity-0 group-hover:opacity-100"
                        }`}
                        style={{ color: THEME.accent }}
                      >
                        恢复
                      </span>
                    </button>
                  );
                })}
              </div>
              <div
                className="pointer-events-none mt-1.5 flex h-[62px] shrink-0 items-center overflow-hidden rounded-lg border px-2.5 py-1.5"
                style={{
                  backgroundColor: hoveredHidden
                    ? "rgba(245, 237, 192, 0.9)"
                    : "rgba(245, 237, 192, 0.45)",
                  borderColor: THEME.border,
                }}
              >
                {hoveredHidden ? (
                  <p
                    className="line-clamp-3 w-full text-[11px] leading-[1.45] whitespace-pre-wrap break-words"
                    style={{ color: "#4B4637" }}
                  >
                    {hoveredHidden.preview || "（空白便签）"}
                  </p>
                ) : (
                  <p
                    className="w-full text-center text-[11px]"
                    style={{ color: THEME.muted }}
                  >
                    悬停便签预览内容，点击恢复到桌面
                  </p>
                )}
              </div>
            </div>
          </>
        )}

        <MenuDivider />
        <MenuRow
          icon={Settings}
          label="设置"
          onClick={() => void trayBridge.openSettings()}
        />
        <MenuRow
          icon={ArrowUpCircle}
          label="检查更新"
          onClick={() => void trayBridge.checkUpdates()}
        />

        <MenuDivider />
        <MenuRow
          icon={Power}
          label="退出 DayNote"
          onClick={() => void trayBridge.quitApp()}
          danger
        />
      </div>
    </div>
  );
}
