import { BookOpen, Check, Copy, ExternalLink, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { noteBridge, syncBridge } from "../lib/bridge";
import { useI18n } from "../lib/i18n";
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
  const { t } = useI18n();
  const [notes, setNotes] = useState<Note[]>([]);
  const [endpoints, setEndpoints] = useState<McpEndpoints | null>(null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<VisibilityFilter>("all");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const copiedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [toggleBusy, setToggleBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    return () => {
      if (copiedTimerRef.current) {
        clearTimeout(copiedTimerRef.current);
        copiedTimerRef.current = null;
      }
    };
  }, []);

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
    if (copiedTimerRef.current) {
      clearTimeout(copiedTimerRef.current);
    }
    copiedTimerRef.current = setTimeout(() => {
      copiedTimerRef.current = null;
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
        <div className={GROUP_TITLE_CLASS}>{t("mcp.cloudGroup")}</div>
        <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
          <div className="flex flex-col gap-3 p-3.5">
            <div className="text-[13px] font-semibold">
              {t("mcp.signInTitle")}
            </div>
            <p
              className="text-[11.5px] leading-relaxed"
              style={{ color: THEME.muted }}
            >
              {t("mcp.signInDesc")}
            </p>
            <div>
              <button
                type="button"
                className={PRIMARY_BUTTON_CLASS}
                onClick={onNavigateAccount}
              >
                {t("mcp.goToAccount")}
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
  const agentPrompt = t("mcp.agentPromptTemplate", { url: stdUrl });

  return (
    <div>
      <div className={GROUP_TITLE_CLASS}>{t("mcp.accessGroup")}</div>
      <section className={SECTION_CARD_CLASS} style={SECTION_CARD_STYLE}>
        <div className="flex flex-col gap-3 p-3.5">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="text-[13px] font-semibold">
                  {t("mcp.enableGateway")}
                </span>
                {isExpired ? (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    {t("mcp.statusExpired")}
                  </span>
                ) : sync.mcpEnabled ? (
                  <span className="rounded-full bg-emerald-600/10 px-2 py-0.5 text-[10.5px] font-semibold text-emerald-700">
                    {t("mcp.statusRunning")}
                  </span>
                ) : (
                  <span className="rounded-full bg-[#503E14]/[0.08] px-2 py-0.5 text-[10.5px] font-semibold text-[#7A725A]">
                    {t("mcp.statusOff")}
                  </span>
                )}
              </div>
              <div
                className="mt-0.5 text-[11.5px]"
                style={{ color: THEME.muted }}
              >
                {t("mcp.enableDesc")}
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={sync.mcpEnabled && !isExpired}
              aria-label={t("mcp.enableGateway")}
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

          <div className="h-px" style={{ backgroundColor: THEME.border }} />

          {sync.mcpEnabled && !isExpired ? (
            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-[11.5px] font-semibold">
                  {t("mcp.endpointLabel")}
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                    onClick={() => handleCopy("agentPrompt", agentPrompt)}
                  >
                    {copiedKey === "agentPrompt" ? (
                      <Check className="h-3 w-3 text-emerald-700" />
                    ) : (
                      <Copy className="h-3 w-3" />
                    )}
                    <span>
                      {copiedKey === "agentPrompt"
                        ? t("mcp.agentPromptCopied")
                        : t("mcp.copyAgentPrompt")}
                    </span>
                  </button>
                  <button
                    type="button"
                    className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                    onClick={() =>
                      void noteBridge
                        .openExternalUrl(`${baseOrigin}/docs/mcp`)
                        .catch(() => {})
                    }
                  >
                    <BookOpen className="h-3 w-3" />
                    <span>{t("mcp.docsLinkBtn")}</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>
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
                  <span>{copiedKey === "standard" ? t("common.copied") : t("common.copy")}</span>
                </button>
              </div>

              <div className="mt-1 flex items-center justify-between gap-3">
                <span
                  className="text-[11px] leading-snug"
                  style={{ color: THEME.muted }}
                >
                  {t("mcp.webManageHint")}
                </span>
                <button
                  type="button"
                  className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                  onClick={() =>
                    void noteBridge
                      .openExternalUrl(`${baseOrigin}/?tab=mcp`)
                      .catch(() => {})
                  }
                >
                  <span>{t("mcp.webManageBtn")}</span>
                  <ExternalLink className="h-3 w-3" />
                </button>
              </div>
            </div>
          ) : (
            <div className="flex items-center justify-between gap-3">
              <span
                className="text-[11px] leading-snug"
                style={{ color: THEME.muted }}
              >
                {t("mcp.webManageHint")}
              </span>
              <button
                type="button"
                className={`${SECONDARY_BUTTON_CLASS} h-6 px-2.5 text-[11px]`}
                onClick={() =>
                  void noteBridge
                    .openExternalUrl(`${baseOrigin}/docs/mcp`)
                    .catch(() => {})
                }
              >
                <BookOpen className="h-3 w-3" />
                <span>{t("mcp.docsLinkBtn")}</span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </div>
          )}
        </div>
      </section>

      <div className="mb-1.5 mt-4 flex items-center justify-between px-0.5 text-[11px]">
        <span className="font-semibold tracking-[0.05em] text-[#A79E80]">
          {t("mcp.visibilityGroup", { visible: visibleCount, total: notes.length })}
        </span>
        <span style={{ color: THEME.faint }}>{t("mcp.visibilityHint")}</span>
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
              placeholder={t("mcp.filterPlaceholder")}
              className="min-w-0 flex-1 bg-transparent text-xs text-[#23201A] outline-none placeholder:text-[#A79E80]"
            />
          </label>
          <div className="flex shrink-0 items-center gap-1">
            {(
              [
                ["all", t("mcp.filterAll")],
                ["visible", t("mcp.filterVisible")],
                ["hidden", t("mcp.filterHidden")],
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
              {notes.length === 0 ? t("mcp.noNotes") : t("mcp.noMatchedNotes")}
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
                      {note.meta.title || t("common.untitled")}
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: THEME.faint }}
                    >
                      {visible ? t("mcp.aiReadable") : t("mcp.aiHidden")}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={visible}
                    aria-label={t("mcp.allowAccessAria", { title: note.meta.title })}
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
