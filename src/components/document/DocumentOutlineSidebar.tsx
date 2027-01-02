import { ListTree, PanelLeftClose } from "lucide-react";
import { useEffect, useRef } from "react";
import type { OutlineItem } from "../../lib/documentOutline";
import { useI18n } from "../../lib/i18n";
import { Tooltip } from "../ui/Tooltip";

const OUTLINE_THEME = {
  bg: "#F8F5EC",
  border: "#E6E0D0",
  muted: "#7A725A",
  faint: "#A59D86",
  accent: "#E8844E",
} as const;

interface DocumentOutlineSidebarProps {
  items: readonly OutlineItem[];
  activeIndex: number;
  outlineShortcut: string;
  onSelectHeading: (lineNumber: number) => void;
  onClose: () => void;
}

export function DocumentOutlineSidebar({
  items,
  activeIndex,
  outlineShortcut,
  onSelectHeading,
  onClose,
}: DocumentOutlineSidebarProps) {
  const { t } = useI18n();
  const itemRefs = useRef<Map<number, HTMLButtonElement>>(new Map());

  useEffect(() => {
    if (activeIndex < 0) return;
    const el = itemRefs.current.get(activeIndex);
    if (el && typeof el.scrollIntoView === "function") {
      el.scrollIntoView({ block: "nearest" });
    }
  }, [activeIndex]);

  return (
    <aside
      aria-label={t("doc.outline.title")}
      className="flex w-[228px] shrink-0 flex-col border-r select-none"
      style={{
        backgroundColor: OUTLINE_THEME.bg,
        borderColor: OUTLINE_THEME.border,
      }}
    >
      <div
        className="flex h-9 shrink-0 items-center justify-between border-b px-3"
        style={{ borderColor: OUTLINE_THEME.border }}
      >
        <div className="flex min-w-0 items-center gap-1.5">
          <ListTree
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: OUTLINE_THEME.muted }}
          />
          <span
            className="truncate text-[11.5px] font-semibold tracking-wide"
            style={{ color: OUTLINE_THEME.muted }}
          >
            {t("doc.outline.title")}
          </span>
          {items.length > 0 && (
            <span
              className="rounded-full px-1.5 font-mono text-[10px] font-medium"
              style={{
                backgroundColor: "rgba(122, 114, 90, 0.12)",
                color: OUTLINE_THEME.muted,
              }}
            >
              {items.length}
            </span>
          )}
        </div>
        <Tooltip content={t("doc.outline.hide")} shortcut={outlineShortcut}>
          <button
            type="button"
            aria-label={t("doc.outline.hide")}
            onClick={onClose}
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A]"
          >
            <PanelLeftClose className="h-3.5 w-3.5" />
          </button>
        </Tooltip>
      </div>

      <nav
        aria-label={t("doc.outline.title")}
        className="min-h-0 flex-1 overflow-y-auto px-2 py-2 [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-black/[0.12] hover:[&::-webkit-scrollbar-thumb]:bg-black/[0.22]"
      >
        {items.length === 0 ? (
          <div
            className="flex h-full min-h-[120px] items-center justify-center px-3 text-center text-[12px]"
            style={{ color: OUTLINE_THEME.faint }}
          >
            {t("doc.outline.empty")}
          </div>
        ) : (
          <ul className="space-y-0.5">
            {items.map((item, idx) => {
              const isActive = idx === activeIndex;
              const indentPx = 10 + Math.min(item.depth, 5) * 12;
              return (
                <li key={item.fingerprint} className="flex">
                  <Tooltip
                    content={item.text}
                    side="right"
                    align="start"
                    shrinkable
                    wrapperClassName="w-full"
                  >
                    <button
                      type="button"
                      ref={(el) => {
                        if (el) itemRefs.current.set(idx, el);
                        else itemRefs.current.delete(idx);
                      }}
                      aria-current={isActive ? "location" : undefined}
                      onClick={() => onSelectHeading(item.lineNumber)}
                      className={`relative flex w-full min-w-0 items-center rounded-md py-1.5 pr-2 text-left text-[12.5px] leading-snug transition ${
                        isActive
                          ? "bg-[#E8844E]/12 font-semibold text-[#23201A]"
                          : "text-[#5C5543] hover:bg-black/[0.045] hover:text-[#23201A]"
                      }`}
                      style={{ paddingLeft: `${indentPx}px` }}
                    >
                      {isActive && (
                        <span
                          aria-hidden="true"
                          className="absolute bottom-1.5 left-1 top-1.5 w-[2.5px] rounded-full"
                          style={{ backgroundColor: OUTLINE_THEME.accent }}
                        />
                      )}
                      <span className="truncate">{item.text}</span>
                    </button>
                  </Tooltip>
                </li>
              );
            })}
          </ul>
        )}
      </nav>
    </aside>
  );
}
