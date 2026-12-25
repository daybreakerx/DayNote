import { BookOpen, Check, Pin, Plus, Search, X } from "lucide-react";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  cheatsheetBridge,
  settingsBridge,
  type CheatSheetTarget,
} from "../lib/bridge";
import {
  isWin10CssFrame,
  useRevealUtilityWindow,
  useWin10TransparentDocument,
  WIN10_FRAME_CARD_CLASSES,
  Win10FrameWrapper,
} from "../lib/windowFrame";
import {
  buildShortcutGroups,
  getSyntaxCategories,
  matchesShortcutQuery,
  matchesSyntaxQuery,
  type SyntaxItem,
} from "../lib/cheatsheetData";
import { useI18n, type TranslationKey, type TranslationParams } from "../lib/i18n";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type ShortcutConfig,
} from "../types/settings";
import { Tooltip } from "./Tooltip";

const THEME = {
  background: "#FCF6CE",
  header: "#F5EDC0",
  border: "#E7DDB0",
  borderStrong: "#DCCF9C",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

type CheatSheetTab = "syntax" | "keys";

interface ToastState {
  message: string;
  isError: boolean;
}

const SCROLLABLE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar]:w-[5px] [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function KeycapSequence({ label }: { label: string }) {
  const sequences = label
    .split(" · ")
    .map((seq) =>
      seq
        .split("+")
        .map((part) => part.trim())
        .filter(Boolean)
    )
    .filter((parts) => parts.length > 0);
  if (sequences.length === 0) return null;

  return (
    <span className="inline-flex items-center gap-1.5">
      {sequences.map((parts, seqIndex) => (
        <span
          key={`${parts.join("+")}-${seqIndex}`}
          className="inline-flex items-center gap-1.5"
        >
          {seqIndex > 0 && (
            <span className="text-[10px]" style={{ color: THEME.faint }}>
              ·
            </span>
          )}
          <span className="inline-flex items-center gap-0.5">
            {parts.map((part, index) => (
              <span
                key={`${part}-${index}`}
                className="inline-flex items-center gap-0.5"
              >
                {index > 0 && (
                  <span className="text-[9.5px]" style={{ color: THEME.faint }}>
                    +
                  </span>
                )}
                <kbd
                  className="inline-flex h-[18px] items-center rounded border border-b-2 px-[5px] font-mono text-[10px] font-medium leading-none whitespace-nowrap"
                  style={{
                    backgroundColor: "#FFFDF0",
                    borderColor: THEME.borderStrong,
                    color: "#4B4535",
                  }}
                >
                  {part}
                </kbd>
              </span>
            ))}
          </span>
        </span>
      ))}
    </span>
  );
}

const ALL_CATEGORY = "__all__";

function renderSyntaxPreview(
  item: SyntaxItem,
  t: (key: TranslationKey, params?: TranslationParams) => string
): ReactNode {
  switch (item.previewKind) {
    case "bold":
      return <strong className="font-bold">{t("cheatsheet.preview.bold")}</strong>;
    case "italic":
      return <em className="italic">{t("cheatsheet.preview.italic")}</em>;
    case "strike":
      return <s className="line-through opacity-65">{t("cheatsheet.preview.strike")}</s>;
    case "highlight":
      return (
        <mark className="rounded-[3px] bg-[#FACC15]/48 px-[3px] text-inherit">
          {t("cheatsheet.preview.highlight")}
        </mark>
      );
    case "code":
      return (
        <code className="rounded-[4px] bg-black/[0.07] px-[5px] py-[1px] font-mono text-[0.86em]">
          {t("cheatsheet.preview.code")}
        </code>
      );
    case "h1":
      return <span className="text-[15px] font-bold">{t("cheatsheet.preview.h1")}</span>;
    case "h2":
      return <span className="text-[13.5px] font-bold">{t("cheatsheet.preview.h2")}</span>;
    case "h3":
      return <span className="text-[12.5px] font-bold">{t("cheatsheet.preview.h3")}</span>;
    case "fold":
      return (
        <span className="text-[11.5px]" style={{ color: THEME.muted }}>
          {item.staticDescription}
        </span>
      );
    case "ul":
      return <span>{t("cheatsheet.preview.ul")}</span>;
    case "ol":
      return <span>{t("cheatsheet.preview.ol")}</span>;
    case "todo":
      return (
        <span className="inline-flex items-center gap-1.5">
          <span className="inline-block h-3 w-3 shrink-0 rounded-[3px] border-[1.5px] border-black/35" />
          <span>{t("cheatsheet.preview.todo")}</span>
        </span>
      );
    case "done":
      return (
        <span className="inline-flex items-center gap-1.5">
          <span
            className="inline-grid h-3 w-3 shrink-0 place-items-center rounded-[3px] border-[1.5px]"
            style={{
              backgroundColor: THEME.accent,
              borderColor: THEME.accent,
            }}
          >
            <span className="h-[3.5px] w-[6.5px] -translate-y-[0.5px] -rotate-45 border-b-[1.6px] border-l-[1.6px] border-white" />
          </span>
          <s className="line-through opacity-65">{t("cheatsheet.preview.done")}</s>
        </span>
      );
    case "qtodo":
      return (
        <span className="text-[11.5px]" style={{ color: THEME.muted }}>
          {item.staticDescription}
        </span>
      );
    case "quote":
      return (
        <span className="border-l-[2.5px] border-black/25 pl-[7px] opacity-85">
          {t("cheatsheet.preview.quote")}
        </span>
      );
    case "hr":
      return (
        <span className="inline-flex w-full items-center gap-[7px]">
          <span
            className="shrink-0 text-[11.5px]"
            style={{ color: THEME.muted }}
          >
            {t("cheatsheet.preview.hr")}
          </span>
          <span className="h-px flex-1 bg-black/22" />
        </span>
      );
    case "link":
      return <span className="underline underline-offset-2">{t("cheatsheet.preview.link")}</span>;
    case "wikilink":
      return (
        <span
          className="underline decoration-dashed underline-offset-[3px]"
          style={{ color: THEME.accent }}
        >
          {t("cheatsheet.preview.wikilink")}
        </span>
      );
    case "image":
      return (
        <span className="text-[11px]" style={{ color: THEME.muted }}>
          {item.staticDescription}
        </span>
      );
    case "yaml":
      return (
        <span className="inline-block rounded-full bg-[#E8844E]/15 px-1.5 py-0 text-[11px] text-[#A85426]">
          {item.staticDescription}
        </span>
      );
  }
}

export function CheatSheetWindow() {
  const win10Frame = isWin10CssFrame();
  useWin10TransparentDocument(win10Frame);
  useRevealUtilityWindow(true);

  const [activeTab, setActiveTab] = useState<CheatSheetTab>("syntax");
  const [query, setQuery] = useState("");
  const { locale, t } = useI18n();
  const [selectedCategory, setSelectedCategory] = useState<string>(ALL_CATEGORY);
  useEffect(() => {
    setSelectedCategory(ALL_CATEGORY);
  }, [locale]);
  const [pinned, setPinned] = useState(true);
  const [target, setTarget] = useState<CheatSheetTarget | null>(null);
  const [shortcuts, setShortcuts] = useState<ShortcutConfig>(DEFAULT_SHORTCUTS);
  const [toast, setToast] = useState<ToastState | null>(null);

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const queryRef = useRef(query);
  queryRef.current = query;

  const showToast = useCallback((message: string, isError = false) => {
    setToast({ message, isError });
    if (toastTimerRef.current) {
      clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = setTimeout(() => {
      toastTimerRef.current = null;
      setToast(null);
    }, 1900);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current) {
        clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
    };
  }, []);

  // Subscribe to target changes first, then fetch initial target note.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let updatedByEvent = false;

    fireAndForget(
      Promise.resolve(
        cheatsheetBridge.subscribeTargetChanged((next) => {
          if (!active) return;
          updatedByEvent = true;
          setTarget(next);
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
      Promise.resolve(cheatsheetBridge.getTarget()).then((initial) => {
        if (!active || updatedByEvent) return;
        setTarget(initial);
      })
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  // Subscribe to settings changes first, then fetch initial shortcut config.
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    let updatedByEvent = false;

    fireAndForget(
      Promise.resolve(
        settingsBridge.subscribeSettingsChanged((snapshot) => {
          if (!active || !snapshot) return;
          updatedByEvent = true;
          setShortcuts(snapshot.shortcuts);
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
      Promise.resolve(settingsBridge.getSettings()).then((snapshot) => {
        if (!active || !snapshot || updatedByEvent) return;
        setShortcuts(snapshot.shortcuts);
      })
    );

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  // Keyboard shortcuts: `/` focuses search, `Ctrl+F` focuses search, `Esc` clears or closes.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (
        event.key === "/" &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey
      ) {
        const activeEl = document.activeElement as HTMLElement | null;
        const isTyping =
          activeEl !== null &&
          (activeEl.tagName === "INPUT" ||
            activeEl.tagName === "TEXTAREA" ||
            activeEl.isContentEditable);
        if (!isTyping) {
          event.preventDefault();
          searchInputRef.current?.focus();
          return;
        }
      }

      if (event.key === "Escape") {
        event.preventDefault();
        if (queryRef.current.length > 0) {
          setQuery("");
          return;
        }
        fireAndForget(cheatsheetBridge.closeWindow());
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const syntaxCategories = useMemo(
    () => getSyntaxCategories(locale),
    [locale]
  );

  const shortcutGroups = useMemo(
    () => buildShortcutGroups(shortcuts, locale),
    [shortcuts, locale]
  );

  const categoryChips = useMemo(() => {
    const list =
      activeTab === "syntax"
        ? syntaxCategories.map((c) => c.category)
        : shortcutGroups.map((g) => g.category);
    return [ALL_CATEGORY, ...list];
  }, [activeTab, syntaxCategories, shortcutGroups]);

  const normalizedQuery = query.trim().toLowerCase();

  const filteredSyntax = useMemo(() => {
    return syntaxCategories.filter(
      (cat) =>
        selectedCategory === ALL_CATEGORY || selectedCategory === cat.category
    )
      .map((cat) => ({
        category: cat.category,
        items: cat.items.filter((item) =>
          matchesSyntaxQuery(item, cat.category, normalizedQuery)
        ),
      }))
      .filter((cat) => cat.items.length > 0);
  }, [normalizedQuery, selectedCategory, syntaxCategories]);

  const filteredShortcuts = useMemo(() => {
    return shortcutGroups
      .filter(
        (group) =>
          selectedCategory === ALL_CATEGORY || selectedCategory === group.category
      )
      .map((group) => ({
        category: group.category,
        items: group.items.filter((entry) =>
          matchesShortcutQuery(entry, group.category, normalizedQuery)
        ),
      }))
      .filter((group) => group.items.length > 0);
  }, [normalizedQuery, selectedCategory, shortcutGroups]);

  const handleTogglePin = async () => {
    const nextPinned = !pinned;
    setPinned(nextPinned);
    try {
      await cheatsheetBridge.setAlwaysOnTop(nextPinned);
    } catch {
      setPinned(!nextPinned);
    }
  };

  const handleSwitchTab = (tab: CheatSheetTab) => {
    setActiveTab(tab);
    setSelectedCategory(ALL_CATEGORY);
  };

  const handleInsertItem = async (item: SyntaxItem) => {
    if (item.static || !item.insert) return;
    try {
      const updatedTarget = await cheatsheetBridge.insertMarkdown(item.insert);
      setTarget(updatedTarget);
      showToast(t("cheatsheet.inserted", { src: item.src }));
    } catch (error) {
      showToast(getErrorMessage(error), true);
    }
  };

  const globalCheatLabel = formatShortcutLabel(shortcuts.cheatSheet);
  const inNoteCheatLabel = formatShortcutLabel("CmdOrCtrl+Slash") || "Ctrl+/";

  return (
    <Win10FrameWrapper win10Frame={win10Frame}>
      <div
        className={`relative flex h-full w-full flex-col overflow-hidden border select-none ${
          win10Frame ? WIN10_FRAME_CARD_CLASSES : ""
        }`}
        style={{
          backgroundColor: THEME.background,
          color: THEME.text,
          borderColor: THEME.border,
        }}
      >
      {/* Frameless Header */}
      <header
        data-tauri-drag-region
        className="flex h-9 shrink-0 items-center gap-2 border-b pr-1.5 pl-3"
        style={{
          backgroundColor: THEME.header,
          borderColor: THEME.border,
        }}
      >
        <div
          data-tauri-drag-region
          className="flex min-w-0 flex-1 items-center gap-[7px] text-[12.5px] font-semibold"
        >
          <BookOpen className="pointer-events-none h-3.5 w-3.5 shrink-0" />
          <span data-tauri-drag-region className="truncate">
            {t("cheatsheet.title")}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-0.5">
          <Tooltip content={pinned ? t("common.unpinWindow") : t("common.pinWindow")} align="end">
            <button
              type="button"
              aria-label={pinned ? t("common.unpinWindow") : t("common.pinWindow")}
              onClick={() => void handleTogglePin()}
              className={`grid h-[26px] w-[26px] place-items-center rounded-[7px] transition hover:bg-black/[0.06] ${
                pinned
                  ? "opacity-100"
                  : "opacity-70 hover:opacity-100"
              }`}
            >
              <Pin
                className="h-3.5 w-3.5"
                style={{
                  transform: pinned ? "rotate(0deg)" : "rotate(45deg)",
                }}
              />
            </button>
          </Tooltip>

          <Tooltip content={t("common.close")} shortcut="Esc" align="end">
            <button
              type="button"
              aria-label={t("common.close")}
              onClick={() => fireAndForget(cheatsheetBridge.closeWindow())}
              className="grid h-[26px] w-[26px] place-items-center rounded-[7px] opacity-70 transition hover:bg-black/[0.06] hover:opacity-100"
            >
              <X className="h-[15px] w-[15px]" />
            </button>
          </Tooltip>
        </div>
      </header>

      {/* Compact Toolbar */}
      <div
        className="flex shrink-0 flex-col gap-[7px] border-b px-3 py-2"
        style={{
          borderColor: THEME.border,
          backgroundColor: "rgba(255, 255, 255, 0.18)",
        }}
      >
        <div className="flex items-center gap-2">
          <label className="flex h-[30px] min-w-0 flex-1 items-center gap-[7px] rounded-[9px] border border-[#E7DDB0] bg-[#FFFDF4] px-2.5 text-[#7A725A] transition focus-within:border-[#E8844E] focus-within:bg-white focus-within:shadow-[0_0_0_3px_rgba(232,132,78,0.15)]">
            <Search className="h-[13px] w-[13px] shrink-0" />
            <input
              ref={searchInputRef}
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={
                activeTab === "syntax" ? t("cheatsheet.searchSyntax") : t("cheatsheet.searchShortcuts")
              }
              className="min-w-0 flex-1 border-0 bg-transparent text-xs text-[#23201A] outline-none placeholder:text-[#A79E80]"
            />
            {query.length > 0 ? (
              <button
                type="button"
                aria-label={t("common.clearSearch")}
                onClick={() => {
                  setQuery("");
                  searchInputRef.current?.focus();
                }}
                className="grid h-4 w-4 shrink-0 place-items-center rounded text-[#7A725A] transition-colors hover:bg-[#F1E7B2] hover:text-[#23201A]"
              >
                <X className="h-3 w-3" />
              </button>
            ) : (
              <kbd
                className="inline-flex h-[18px] shrink-0 items-center rounded border border-b-2 px-[5px] font-mono text-[10px] font-medium leading-none"
                style={{
                  backgroundColor: "#FFFDF0",
                  borderColor: THEME.borderStrong,
                  color: "#4B4535",
                }}
              >
                /
              </kbd>
            )}
          </label>

          <div
            role="tablist"
            aria-label={t("cheatsheet.viewSwitchAria")}
            className="inline-flex shrink-0 gap-px rounded-[9px] border border-[#503E14]/[0.08] bg-[#503E14]/[0.06] p-[2px]"
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === "syntax"}
              onClick={() => handleSwitchTab("syntax")}
              className={`h-6 rounded-[7px] px-2.5 text-[11.5px] whitespace-nowrap transition ${
                activeTab === "syntax"
                  ? "bg-[#FFFDF4] font-semibold text-[#23201A] shadow-[0_1px_2px_rgba(80,62,20,0.16),0_0_0_1px_rgba(80,62,20,0.05)]"
                  : "text-[#7A725A] hover:text-[#23201A]"
              }`}
            >
              {t("cheatsheet.tabSyntax")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === "keys"}
              onClick={() => handleSwitchTab("keys")}
              className={`h-6 rounded-[7px] px-2.5 text-[11.5px] whitespace-nowrap transition ${
                activeTab === "keys"
                  ? "bg-[#FFFDF4] font-semibold text-[#23201A] shadow-[0_1px_2px_rgba(80,62,20,0.16),0_0_0_1px_rgba(80,62,20,0.05)]"
                  : "text-[#7A725A] hover:text-[#23201A]"
              }`}
            >
              {t("cheatsheet.tabShortcuts")}
            </button>
          </div>
        </div>

        {/* Category Chips */}
        <div className="flex items-center gap-[3px] overflow-x-auto [&::-webkit-scrollbar]:hidden">
          {categoryChips.map((cat) => {
            const isActive = selectedCategory === cat;
            return (
              <button
                key={cat}
                type="button"
                onClick={() => setSelectedCategory(cat)}
                className={`h-6 shrink-0 rounded-full border px-2 text-[11px] whitespace-nowrap transition-colors ${
                  isActive
                    ? "border-[#DCCF9C] bg-[#FFFBEA] font-semibold text-[#23201A]"
                    : "border-transparent text-[#7A725A] hover:text-[#23201A]"
                }`}
              >
                {cat === ALL_CATEGORY ? t("common.all") : cat}
              </button>
            );
          })}
        </div>
      </div>

      {/* Main Content List */}
      <main className={`min-h-0 flex-1 px-3 pt-2 pb-3 ${SCROLLABLE_CLASS}`}>
        {activeTab === "syntax" ? (
          filteredSyntax.length === 0 ? (
            <div
              className="py-7 text-center text-[11.5px]"
              style={{ color: THEME.faint }}
            >
              {t("common.noMatches")}
            </div>
          ) : (
            filteredSyntax.map((group) => (
              <section key={group.category} className="mb-2.5 last:mb-0">
                <div
                  className="px-[3px] pb-1 text-[10.5px] font-semibold tracking-[0.05em]"
                  style={{ color: THEME.faint }}
                >
                  {group.category}
                </div>
                <div
                  className="overflow-hidden rounded-[10px] border"
                  style={{
                    backgroundColor: "rgba(255, 255, 255, 0.46)",
                    borderColor: THEME.border,
                  }}
                >
                  {group.items.map((item) => {
                    const shortcutLabel = item.shortcut
                      ? formatShortcutLabel(item.shortcut)
                      : "";
                    const rowClass =
                      "grid w-full grid-cols-[116px_minmax(0,1fr)_116px_20px] items-center gap-2 min-h-[33px] py-1 pl-[11px] pr-2 border-t border-[#786428]/[0.08] first:border-t-0 text-left transition-colors";

                    if (item.static || !item.insert) {
                      return (
                        <div
                          key={item.id}
                          className={`${rowClass} cursor-default hover:bg-white/[0.35]`}
                        >
                          <div className="min-w-0 truncate text-[12.5px] leading-[1.35]">
                            {renderSyntaxPreview(item, t)}
                          </div>
                          <code className="max-w-full justify-self-start truncate rounded-[5px] bg-[#503E14]/[0.06] px-1.5 py-0.5 font-mono text-[11px] font-medium leading-[1.35] text-[#5A533F]">
                            {item.src}
                          </code>
                          <span className="justify-self-end">
                            {shortcutLabel && (
                              <KeycapSequence label={shortcutLabel} />
                            )}
                          </span>
                          <span aria-hidden="true" className="h-5 w-5" />
                        </div>
                      );
                    }

                    return (
                      <button
                        key={item.id}
                        type="button"
                        onClick={() => void handleInsertItem(item)}
                        className={`${rowClass} group cursor-pointer hover:bg-[#E8844E]/[0.09]`}
                      >
                        <div className="min-w-0 truncate text-[12.5px] leading-[1.35]">
                          {renderSyntaxPreview(item, t)}
                        </div>
                        <code className="max-w-full justify-self-start truncate rounded-[5px] bg-[#503E14]/[0.06] px-1.5 py-0.5 font-mono text-[11px] font-medium leading-[1.35] text-[#5A533F]">
                          {item.src}
                        </code>
                        <span className="justify-self-end">
                          {shortcutLabel && (
                            <KeycapSequence label={shortcutLabel} />
                          )}
                        </span>
                        <span
                          aria-hidden="true"
                          className="grid h-5 w-5 place-items-center rounded-[5px] text-[#A79E80] opacity-0 transition-all group-hover:bg-[#E8844E]/[0.14] group-hover:text-[#E8844E] group-hover:opacity-100"
                        >
                          <Plus className="h-[13px] w-[13px] stroke-[2.2]" />
                        </span>
                      </button>
                    );
                  })}
                </div>
              </section>
            ))
          )
        ) : filteredShortcuts.length === 0 ? (
          <div
            className="py-7 text-center text-[11.5px]"
            style={{ color: THEME.faint }}
          >
            {t("common.noMatches")}
          </div>
        ) : (
          filteredShortcuts.map((group) => (
            <section key={group.category} className="mb-2.5 last:mb-0">
              <div
                className="px-[3px] pb-1 text-[10.5px] font-semibold tracking-[0.05em]"
                style={{ color: THEME.faint }}
              >
                {group.category}
              </div>
              <div
                className="overflow-hidden rounded-[10px] border"
                style={{
                  backgroundColor: "rgba(255, 255, 255, 0.46)",
                  borderColor: THEME.border,
                }}
              >
                {group.items.map((entry) => (
                  <div
                    key={entry.id}
                    className="flex min-h-8 items-center justify-between gap-2.5 border-t border-[#786428]/[0.08] px-[11px] py-1 text-[12.5px] first:border-t-0 hover:bg-white/[0.45]"
                  >
                    <span className="min-w-0 truncate">{entry.label}</span>
                    {entry.keys ? (
                      entry.isGesture ? (
                        <span
                          className="shrink-0 text-[11px]"
                          style={{ color: THEME.muted }}
                        >
                          {entry.keys}
                        </span>
                      ) : (
                        <span className="shrink-0">
                          <KeycapSequence label={entry.keys} />
                        </span>
                      )
                    ) : (
                      <span
                        className="shrink-0 text-[11px]"
                        style={{ color: THEME.faint }}
                      >
                        {t("common.notSet")}
                      </span>
                    )}
                  </div>
                ))}
              </div>
            </section>
          ))
        )}
      </main>

      {/* Bottom Feedback Toast */}
      {toast && (
        <div
          role="status"
          aria-live="polite"
          className={`pointer-events-none absolute bottom-[44px] left-1/2 z-30 flex -translate-x-1/2 items-center gap-1.5 rounded-[10px] px-3 py-1.5 text-xs whitespace-nowrap shadow-[0_8px_24px_-6px_rgba(0,0,0,0.35)] ${
            toast.isError
              ? "bg-[#991B1B]/95 text-white"
              : "bg-[#23201A]/92 text-[#FBF7E4]"
          }`}
        >
          {!toast.isError && <Check className="h-3.5 w-3.5 shrink-0 stroke-[2.2]" />}
          <span>{toast.message}</span>
        </div>
      )}

      {/* Footer */}
      <footer
        className="flex h-[34px] shrink-0 items-center justify-between gap-2 border-t px-3 text-[11px]"
        style={{
          backgroundColor: THEME.header,
          borderColor: THEME.border,
          color: THEME.muted,
        }}
      >
        <span className="inline-flex shrink-0 items-center gap-1.5">
          {globalCheatLabel ? (
            <KeycapSequence label={globalCheatLabel} />
          ) : (
            <span style={{ color: THEME.faint }}>{t("common.notSet")}</span>
          )}
          <span>{t("cheatsheet.scopeGlobal")}</span>
          <span aria-hidden="true">·</span>
          <KeycapSequence label={inNoteCheatLabel} />
          <span>{t("cheatsheet.scopeInNote")}</span>
        </span>
        <span className="min-w-0 truncate text-right">
          {target
            ? t("cheatsheet.insertTarget", { title: target.title || t("common.untitled") })
            : t("cheatsheet.noOpenNote")}
        </span>
      </footer>
      </div>
    </Win10FrameWrapper>
  );
}
