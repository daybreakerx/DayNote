import { Check, Copy, ExternalLink, Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { noteBridge, syncBridge } from "../lib/bridge";
import { NOTE_THEMES, type Note } from "../types/note";
import type { McpEndpoints, SyncSnapshot } from "../types/sync";

const THEME = {
  border: "#E7DDB0",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";
const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: THEME.border,
} as const;

const PRIMARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] whitespace-nowrap shrink-0";

const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] whitespace-nowrap shrink-0";

const GHOST_BUTTON_CLASS =
  "inline-flex h-6 items-center justify-center gap-1 rounded-md px-2 text-[11px] font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] whitespace-nowrap shrink-0";

type VisibilityFilter = "all" | "visible" | "hidden";

interface McpSettingsPanelProps {
  sync: SyncSnapshot | null;
  onSyncChange: (next: SyncSnapshot) => void;
  onNavigateAccount: () => void;
}

export function McpSettingsPanel({
  sync,
  onSyncChange,
  onNavigateAccount,
}: McpSettingsPanelProps) {
  const [notes, setNotes] = useState<Note[]>([]);
  const [endpoints, setEndpoints] = useState<McpEndpoints | null>(null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<VisibilityFilter>("all");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [toggleBusy, setToggleBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void noteBridge
      .listNotes()
      .then((list) => {
        if (active) setNotes(list);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [sync?.lastSyncedAt]);

  useEffect(() => {
    if (!sync?.loggedIn) {
      setEndpoints(null);
      return;
    }
    let active = true;
    const base = sync.cloudOrigin.replace(/\/+$/, "");
    setEndpoints({
      standard: `${base}/mcp`,
      gemini: `${base}/mcp/gemini`,
    });
    void syncBridge
      .getMcpOverview()
      .then((overview) => {
        if (active && overview?.endpoints) {
          setEndpoints(overview.endpoints);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [sync?.loggedIn, sync?.cloudOrigin]);

  const visibleCount = useMemo(
    () => notes.filter((n) => n.meta.mcpVisible !== false).length,
    [notes]
  );

  const filteredNotes = useMemo(() => {
    const q = query.trim().toLowerCase();
    return notes.filter((n) => {
      const visible = n.meta.mcpVisible !== false;
      if (filter === "visible" && !visible) return false;
      if (filter === "hidden" && visible) return false;
      if (q && !n.meta.title.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [notes, query, filter]);

  const handleCopy = (key: string, value: string) => {
    void navigator.clipboard?.writeText(value).catch(() => {});
    setCopiedKey(key);
    setTimeout(() => {
      setCopiedKey((prev) => (prev === key ? null : prev));
    }, 1500);
  };

  const handleToggleMcp = async () => {
    if (!sync || toggleBusy) return;
    setToggleBusy(true);
    setError(null);
    try {
      const next = await syncBridge.setMcpEnabled(!sync.mcpEnabled);
      onSyncChange(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setToggleBusy(false);
    }
  };

  const handleToggleNoteMcpVisible = async (note: Note) => {
    const nextVal = !(note.meta.mcpVisible !== false);
    setNotes((prev) =>
      prev.map((item) =>
        item.meta.id === note.meta.id
          ? { ...item, meta: { ...item.meta, mcpVisible: nextVal } }
          : item
      )
    );
    try {
      await noteBridge.patchNote(note.meta.id, { mcpVisible: nextVal });
    } catch {
      // Revert on failure
      setNotes((prev) =>
        prev.map((item) =>
          item.meta.id === note.meta.id
            ? { ...item, meta: { ...item.meta, mcpVisible: !nextVal } }
            : item
        )
      );
    }
  };

  if (!sync?.loggedIn) {
    return (
      <div>
        <div className={GROUP_TITLE_CLASS}>个人云端 MCP</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div className="flex flex-col gap-3 p-3.5">
            <div className="text-[13px] font-semibold">
              登录后启用 AI（MCP）接入
            </div>
            <p
              className="text-[11.5px] leading-relaxed"
              style={{ color: THEME.muted }}
            >
              登录 DayNote 账号并开启云同步后，可将便签安全接入 Claude、Cursor、Gemini 等支持 MCP 的 AI 客户端，并在此统一控制哪些便签对 AI 可见。
            </p>
            <div>
              <button
                type="button"
                className={PRIMARY_BUTTON_CLASS}
                onClick={onNavigateAccount}
              >
                前往「账号」登录
              </button>
            </div>
          </div>
        </section>
      </div>
    );
  }

  const isExpired =
    sync.status === "expired_readonly" ||
    (sync.subscription !== null && !sync.subscription.writable);
  const baseOrigin = sync.cloudOrigin.replace(/\/+$/, "");
  const stdUrl = endpoints?.standard ?? `${baseOrigin}/mcp`;
  const geminiUrl = endpoints?.gemini ?? `${baseOrigin}/mcp/gemini`;

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>MCP 接入</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="text-[13px] font-semibold">
                  启用云端 MCP 网关
                </span>
                {isExpired ? (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    订阅到期不可用
                  </span>
                ) : sync.mcpEnabled ? (
                  <span className="rounded-full bg-emerald-600/10 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-700">
                    运行中
                  </span>
                ) : (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    已关闭
                  </span>
                )}
              </div>
              <div
                className="mt-0.5 text-[11.5px]"
                style={{ color: THEME.muted }}
              >
                允许已授权的 AI 客户端通过 OAuth 2.1 或个人令牌读写你的云端便签
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={sync.mcpEnabled && !isExpired}
              aria-label="启用云端 MCP 网关"
              disabled={toggleBusy || isExpired}
              onClick={() => void handleToggleMcp()}
              className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition disabled:cursor-not-allowed disabled:opacity-50"
              style={{
                backgroundColor:
                  sync.mcpEnabled && !isExpired
                    ? THEME.accent
                    : "rgba(80, 62, 20, 0.16)",
              }}
            >
              <span
                className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                style={{
                  transform:
                    sync.mcpEnabled && !isExpired
                      ? "translateX(16px)"
                      : "translateX(2px)",
                }}
              />
            </button>
          </div>

          {error && (
            <div
              className="rounded-lg border px-2.5 py-1.5 text-[11px]"
              style={{
                backgroundColor: "rgba(220, 38, 38, 0.07)",
                borderColor: "rgba(220, 38, 38, 0.25)",
                color: "#B91C1C",
              }}
            >
              {error}
            </div>
          )}

          {sync.mcpEnabled && !isExpired && (
            <>
              <div className="h-px" style={{ backgroundColor: THEME.border }} />
              <div className="flex flex-col gap-2">
                <div className="text-[11.5px] font-semibold">
                  标准端点（Claude / Cursor / ChatGPT）
                </div>
                <div
                  className="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 font-mono text-[11px]"
                  style={{
                    backgroundColor: "rgba(255, 255, 255, 0.62)",
                    borderColor: THEME.border,
                    color: "#4B4535",
                  }}
                >
                  <span className="min-w-0 flex-1 truncate select-text">
                    {stdUrl}
                  </span>
                  <button
                    type="button"
                    className={GHOST_BUTTON_CLASS}
                    onClick={() => handleCopy("standard", stdUrl)}
                  >
                    {copiedKey === "standard" ? (
                      <Check className="h-3 w-3 text-emerald-700" />
                    ) : (
                      <Copy className="h-3 w-3" />
                    )}
                    <span>{copiedKey === "standard" ? "已复制" : "复制"}</span>
                  </button>
                </div>

                <div className="mt-0.5 text-[11.5px] font-semibold">
                  Gemini 专用端点（手动凭据模式）
                </div>
                <div
                  className="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 font-mono text-[11px]"
                  style={{
                    backgroundColor: "rgba(255, 255, 255, 0.62)",
                    borderColor: THEME.border,
                    color: "#4B4535",
                  }}
                >
                  <span className="min-w-0 flex-1 truncate select-text">
                    {geminiUrl}
                  </span>
                  <button
                    type="button"
                    className={GHOST_BUTTON_CLASS}
                    onClick={() => handleCopy("gemini", geminiUrl)}
                  >
                    {copiedKey === "gemini" ? (
                      <Check className="h-3 w-3 text-emerald-700" />
                    ) : (
                      <Copy className="h-3 w-3" />
                    )}
                    <span>{copiedKey === "gemini" ? "已复制" : "复制"}</span>
                  </button>
                </div>

                <div className="mt-1 flex items-center justify-between gap-3">
                  <span
                    className="text-[11px] leading-snug"
                    style={{ color: THEME.muted }}
                  >
                    个人访问令牌、已授权客户端与 AI 调用审计日志可在网页端管理
                  </span>
                  <button
                    type="button"
                    className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                    onClick={() =>
                      void noteBridge
                        .openExternalUrl(`${baseOrigin}/settings/mcp`)
                        .catch(() => {})
                    }
                  >
                    <span>网页端管理</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
              </div>
            </>
          )}
        </div>
      </section>

      <div className="mb-1.5 mt-4 flex items-center justify-between px-0.5 text-[11px]">
        <span className="font-semibold tracking-[0.05em] text-[#A79E80]">
          便签 AI 可见性（允许 {visibleCount} / {notes.length} 篇）
        </span>
        <span style={{ color: THEME.faint }}>关闭后 AI 无法搜索或读取该便签</span>
      </div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div
          className="flex items-center gap-2 border-b px-3 py-2"
          style={{ borderColor: THEME.border }}
        >
          <label className="flex h-[28px] min-w-0 flex-1 items-center gap-1.5 rounded-lg border border-[#E7DDB0] bg-white/65 px-2 text-[#7A725A] focus-within:border-[#E8844E] focus-within:bg-white">
            <Search className="h-3.5 w-3.5 shrink-0" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="筛选便签标题…"
              className="min-w-0 flex-1 bg-transparent text-xs text-[#23201A] outline-none placeholder:text-[#A79E80]"
            />
          </label>
          <div className="flex shrink-0 items-center gap-1">
            {(
              [
                ["all", "全部"],
                ["visible", "允许"],
                ["hidden", "隐藏"],
              ] as const
            ).map(([k, lbl]) => (
              <button
                key={k}
                type="button"
                onClick={() => setFilter(k)}
                className={`h-6 rounded-full border px-2 text-[11px] transition ${
                  filter === k
                    ? "border-[#DCCF9C] bg-[#FFFBEA] font-semibold text-[#23201A]"
                    : "border-transparent text-[#7A725A] hover:text-[#23201A]"
                }`}
              >
                {lbl}
              </button>
            ))}
          </div>
        </div>

        <div className="max-h-[220px] overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0]">
          {filteredNotes.length === 0 ? (
            <div
              className="py-5 text-center text-[11.5px]"
              style={{ color: THEME.faint }}
            >
              {notes.length === 0 ? "暂无便签" : "没有匹配的便签"}
            </div>
          ) : (
            filteredNotes.map((note) => {
              const visible = note.meta.mcpVisible !== false;
              const swatch =
                NOTE_THEMES[note.meta.color]?.swatch ??
                NOTE_THEMES.yellow.swatch;
              return (
                <div
                  key={note.meta.id}
                  className="flex items-center gap-2.5 border-t border-[#E7DDB0]/65 px-3 py-2 first:border-t-0 hover:bg-white/45"
                >
                  <span
                    className="h-2 w-2 shrink-0 rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.12)]"
                    style={{ backgroundColor: swatch }}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12.5px] font-medium">
                      {note.meta.title || "无标题"}
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: THEME.faint }}
                    >
                      {visible ? "AI 可读写" : "已对 AI 隐藏"}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={visible}
                    aria-label={`允许 AI 访问 ${note.meta.title}`}
                    onClick={() => void handleToggleNoteMcpVisible(note)}
                    className="relative inline-flex h-5 w-[34px] shrink-0 items-center rounded-full transition"
                    style={{
                      backgroundColor: visible
                        ? THEME.accent
                        : "rgba(80, 62, 20, 0.16)",
                    }}
                  >
                    <span
                      className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                      style={{
                        transform: visible
                          ? "translateX(16px)"
                          : "translateX(2px)",
                      }}
                    />
                  </button>
                </div>
              );
            })
          )}
        </div>
      </section>
    </div>
  );
}
