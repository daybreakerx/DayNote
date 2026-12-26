import type { TabSummary } from "../types/note";

/**
 * Layout constants shared by the dynamic top tab strip.
 *
 * The right-side action budget assumes the fully expanded hover state so that
 * revealing Dock/Pin buttons never squeezes the tab strip or changes how many
 * tabs are visible.
 */
export const TAB_LAYOUT_CONSTANTS = {
  // Right-side action area budget when expanded (isMultiTab: every button is 24px, gap-0).
  // Undocked: Dock(24) + Pin(24) + More(24) + Close(24) = 96px
  // Docked:   plus Lock(24) = 120px
  ACTIONS_EXPANDED_UNDOCKED_PX: 96,
  ACTIONS_EXPANDED_DOCKED_PX: 120,

  // Minimum drag strip kept free even while action buttons are expanded (includes the tail drag spacer).
  MIN_DRAG_SPACE_AFTER_HOVER_PX: 20,

  TAB_GAP_PX: 4, // Tailwind gap-1
  TABLIST_PADDING_X_PX: 10, // tablist pl-1.5 (6px) + pr-1 (4px)
  PLUS_BUTTON_WIDTH_PX: 24, // "+" button when there is no overflow
  OVERFLOW_BUTTON_1DIGIT_PX: 42, // "+1" .. "+9"
  OVERFLOW_BUTTON_2DIGIT_PX: 48, // "+10" and above

  ACTIVE_MIN_WIDTH_PX: 76,
  INACTIVE_MIN_WIDTH_PX: 56,
  ACTIVE_EDITING_MIN_PX: 112,
  // Expansion thresholds: prefer showing complete titles up to ~6 CJK chars
  // before adding another visible tab (remaining tabs stay accessible in `+N`).
  ACTIVE_EXPAND_CAP_PX: 130,
  INACTIVE_EXPAND_CAP_PX: 108,

  // Unified max width for active & inactive tabs.
  MAX_TAB_WIDTH_PX: 152,

  // Internal fixed chrome widths matching exact CSS layout (pl-9 + dot-8 + 2×gap-5 + pr-5 + buffer;
  // active also includes the permanent 18px close button).
  ACTIVE_CHROME_PX: 52,
  INACTIVE_CHROME_PX: 34,

  EXTREME_MIN_TAB_WIDTH_PX: 32,
} as const;

export const OVERFLOW_POPOVER_WIDTH_PX = 216;

export interface TopTabLayoutInput {
  tabs: TabSummary[];
  activeTabId: string;
  headerContentWidth: number;
  docked: boolean;
  editingTitle?: boolean;
  measureText?: (title: string, isActive: boolean) => number;
}

export interface TopTabLayoutItem {
  tab: TabSummary;
  isActive: boolean;
  /** 1-based index in the full `tabs` array (matches Ctrl+1..9 ordering). */
  slotNumber: number;
  width: number;
  minWidth: number;
  naturalWidth: number;
  expandNeed: number;
}

export interface OverflowTabItem {
  tab: TabSummary;
  slotNumber: number;
}

export interface TopTabLayoutResult {
  visible: TopTabLayoutItem[];
  overflow: OverflowTabItem[];
  visibleCount: number;
  availForTabs: number;
}

interface BaseTabItem {
  tab: TabSummary;
  isActive: boolean;
  slotNumber: number;
  chromePx: number;
  minWidth: number;
  naturalWidth: number;
  expandNeed: number;
}

const TITLE_FONT_FAMILY =
  '"Segoe UI Variable Text", "Segoe UI", -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif';

const titleWidthCache = new Map<string, number>();
let measureContext: CanvasRenderingContext2D | null | undefined;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function getMeasureContext(): CanvasRenderingContext2D | null {
  if (measureContext !== undefined) return measureContext;
  try {
    if (typeof document === "undefined") {
      measureContext = null;
    } else {
      const canvas = document.createElement("canvas");
      measureContext = canvas.getContext("2d");
    }
  } catch {
    measureContext = null;
  }
  return measureContext;
}

function estimateTextWidth(title: string, isActive: boolean): number {
  let total = 0;
  for (const ch of title) {
    const code = ch.codePointAt(0) ?? 0;
    total += code >= 0x2e80 ? 12 : 6.8;
  }
  return isActive ? total * 1.04 : total;
}

/**
 * Measures a tab title width in CSS pixels. Uses a lazily-created offscreen
 * canvas in the browser and falls back to deterministic character estimation
 * in non-DOM environments (Vitest / Node).
 */
export function measureTabTitleWidth(title: string, isActive: boolean): number {
  const key = `${isActive ? "b" : "n"}:${title}`;
  const cached = titleWidthCache.get(key);
  if (cached !== undefined) return cached;

  const ctx = getMeasureContext();
  let width: number;
  if (ctx) {
    try {
      ctx.font = `${isActive ? 600 : 400} 12px ${TITLE_FONT_FAMILY}`;
      width = Math.ceil(ctx.measureText(title).width);
    } catch {
      width = Math.ceil(estimateTextWidth(title, isActive));
    }
  } else {
    width = Math.ceil(estimateTextWidth(title, isActive));
  }

  if (titleWidthCache.size >= 256) {
    titleWidthCache.clear();
  }
  titleWidthCache.set(key, width);
  return width;
}

/**
 * Allocates pixel widths for visible tabs.
 *
 * - Wide state: every visible tab gets the same width (capped at MAX_TAB_WIDTH_PX).
 * - Transition state: narrower tabs are water-filled toward the longest tab.
 * - Compact state: widest tabs are water-drained while respecting each minWidth.
 * - Extreme narrow: proportional compression with a 32px floor so the strip never overflows.
 */
function safeFinite(value: number, fallback = 0): number {
  return Number.isFinite(value) ? value : fallback;
}

export function allocateTabWidths(
  items: ReadonlyArray<{
    naturalWidth: number;
    minWidth: number;
    chromePx?: number;
    isActive?: boolean;
  }>,
  availForTabs: number
): number[] {
  const n = items.length;
  if (n === 0) return [];
  const avail = Math.max(0, Math.floor(safeFinite(availForTabs, 0)));
  const natural = items.map((item) =>
    Math.max(0, Math.round(safeFinite(item.naturalWidth, 0)))
  );
  const mins = items.map((item) =>
    Math.max(0, Math.round(safeFinite(item.minWidth, 0)))
  );
  const chromes = items.map((item) =>
    Math.max(0, Math.round(safeFinite(item.chromePx ?? 0, 0)))
  );
  const sumNatural = natural.reduce((sum, w) => sum + w, 0);
  const sumMin = mins.reduce((sum, w) => sum + w, 0);
  const maxNatural = Math.max(...natural);

  // Case A: wide state — strictly equal widths.
  if (avail >= n * maxNatural) {
    const equalWidth = Math.min(
      TAB_LAYOUT_CONSTANTS.MAX_TAB_WIDTH_PX,
      Math.floor(avail / n)
    );
    return new Array<number>(n).fill(equalWidth);
  }

  // Case B: transition state — water-fill narrowest tabs toward the longest one.
  if (avail >= sumNatural) {
    const widths = natural.slice();
    let remaining = avail - sumNatural;
    while (remaining > 0) {
      let pick = 0;
      for (let i = 1; i < n; i += 1) {
        if (widths[i] < widths[pick]) pick = i;
      }
      if (widths[pick] >= maxNatural) break;
      widths[pick] += 1;
      remaining -= 1;
    }
    return widths;
  }

  // Case C: compact state — water-drain by remaining text width (width - chromePx)
  // so the active tab never loses text space solely because of its close button,
  // and on ties drain inactive tabs before the active tab.
  if (avail >= sumMin) {
    const widths = natural.slice();
    let excess = sumNatural - avail;
    while (excess > 0) {
      let pick = -1;
      let bestTextWidth = -Infinity;
      for (let i = 0; i < n; i += 1) {
        if (widths[i] <= mins[i]) continue;
        const textWidth = widths[i] - chromes[i];
        if (
          pick === -1 ||
          textWidth > bestTextWidth ||
          (textWidth === bestTextWidth &&
            Boolean(items[pick].isActive) &&
            !items[i].isActive)
        ) {
          pick = i;
          bestTextWidth = textWidth;
        }
      }
      if (pick === -1) break;
      widths[pick] -= 1;
      excess -= 1;
    }
    return widths;
  }

  // Extreme narrow: proportional compression with a 32px floor, total never exceeds avail.
  const floor = TAB_LAYOUT_CONSTANTS.EXTREME_MIN_TAB_WIDTH_PX;
  if (sumMin <= 0) return new Array<number>(n).fill(0);
  let raw = mins.map((min) => Math.max(floor, (min * avail) / sumMin));
  const total = raw.reduce((sum, w) => sum + w, 0);
  if (total > avail && total > 0) {
    const scale = avail / total;
    raw = raw.map((w) => w * scale);
  }
  return raw.map((w) => Math.max(0, Math.floor(w)));
}

export function computeTopTabLayout(input: TopTabLayoutInput): TopTabLayoutResult {
  const { tabs, activeTabId, docked, editingTitle = false } = input;
  const measureText = input.measureText ?? measureTabTitleWidth;
  const headerContentWidth = Math.max(0, input.headerContentWidth);

  if (tabs.length <= 1) {
    const visible: TopTabLayoutItem[] = tabs.map((tab, index) => {
      const isActive = tab.id === activeTabId;
      const chromePx = isActive
        ? editingTitle
          ? TAB_LAYOUT_CONSTANTS.INACTIVE_CHROME_PX
          : TAB_LAYOUT_CONSTANTS.ACTIVE_CHROME_PX
        : TAB_LAYOUT_CONSTANTS.INACTIVE_CHROME_PX;
      const minWidth = isActive
        ? editingTitle
          ? TAB_LAYOUT_CONSTANTS.ACTIVE_EDITING_MIN_PX
          : TAB_LAYOUT_CONSTANTS.ACTIVE_MIN_WIDTH_PX
        : TAB_LAYOUT_CONSTANTS.INACTIVE_MIN_WIDTH_PX;
      const naturalWidth = clamp(
        measureText(tab.title, isActive) + chromePx,
        minWidth,
        TAB_LAYOUT_CONSTANTS.MAX_TAB_WIDTH_PX
      );
      return {
        tab,
        isActive,
        slotNumber: index + 1,
        width: naturalWidth,
        minWidth,
        naturalWidth,
        expandNeed: Math.min(
          naturalWidth,
          isActive
            ? TAB_LAYOUT_CONSTANTS.ACTIVE_EXPAND_CAP_PX
            : TAB_LAYOUT_CONSTANTS.INACTIVE_EXPAND_CAP_PX
        ),
      };
    });
    return {
      visible,
      overflow: [],
      visibleCount: visible.length,
      availForTabs: 0,
    };
  }

  const base: BaseTabItem[] = tabs.map((tab, index) => {
    const isActive = tab.id === activeTabId;
    const chromePx = isActive
      ? editingTitle
        ? TAB_LAYOUT_CONSTANTS.INACTIVE_CHROME_PX
        : TAB_LAYOUT_CONSTANTS.ACTIVE_CHROME_PX
      : TAB_LAYOUT_CONSTANTS.INACTIVE_CHROME_PX;
    const minWidth = isActive
      ? editingTitle
        ? TAB_LAYOUT_CONSTANTS.ACTIVE_EDITING_MIN_PX
        : TAB_LAYOUT_CONSTANTS.ACTIVE_MIN_WIDTH_PX
      : TAB_LAYOUT_CONSTANTS.INACTIVE_MIN_WIDTH_PX;
    const naturalWidth = clamp(
      measureText(tab.title, isActive) + chromePx,
      minWidth,
      TAB_LAYOUT_CONSTANTS.MAX_TAB_WIDTH_PX
    );
    return {
      tab,
      isActive,
      slotNumber: index + 1,
      chromePx,
      minWidth,
      naturalWidth,
      expandNeed: Math.min(
        naturalWidth,
        isActive
          ? TAB_LAYOUT_CONSTANTS.ACTIVE_EXPAND_CAP_PX
          : TAB_LAYOUT_CONSTANTS.INACTIVE_EXPAND_CAP_PX
      ),
    };
  });

  const activeIndex = base.findIndex((item) => item.isActive);

  const projectSlice = (cand: number): { visible: BaseTabItem[]; overflow: BaseTabItem[] } => {
    const visibleIdx: number[] = [];
    for (let i = 0; i < cand; i += 1) visibleIdx.push(i);
    const overflowIdx: number[] = [];
    for (let i = cand; i < base.length; i += 1) {
      if (i !== activeIndex) overflowIdx.push(i);
    }
    if (activeIndex >= cand && cand >= 1) {
      const displaced = visibleIdx[cand - 1];
      visibleIdx[cand - 1] = activeIndex;
      overflowIdx.unshift(displaced);
    }
    return {
      visible: visibleIdx.map((i) => base[i]),
      overflow: overflowIdx.map((i) => base[i]),
    };
  };

  const calcBudget = (cand: number): number => {
    const overflowCount = base.length - cand;
    const endCtrlW =
      overflowCount > 0
        ? overflowCount >= 10
          ? TAB_LAYOUT_CONSTANTS.OVERFLOW_BUTTON_2DIGIT_PX
          : TAB_LAYOUT_CONSTANTS.OVERFLOW_BUTTON_1DIGIT_PX
        : TAB_LAYOUT_CONSTANTS.PLUS_BUTTON_WIDTH_PX;
    const reservedActions = docked
      ? TAB_LAYOUT_CONSTANTS.ACTIONS_EXPANDED_DOCKED_PX
      : TAB_LAYOUT_CONSTANTS.ACTIONS_EXPANDED_UNDOCKED_PX;
    return (
      headerContentWidth -
      reservedActions -
      TAB_LAYOUT_CONSTANTS.TABLIST_PADDING_X_PX -
      TAB_LAYOUT_CONSTANTS.MIN_DRAG_SPACE_AFTER_HOVER_PX -
      endCtrlW -
      (cand + 1) * TAB_LAYOUT_CONSTANTS.TAB_GAP_PX
    );
  };

  let selected = 1;
  for (let cand = base.length; cand >= 2; cand -= 1) {
    const { visible } = projectSlice(cand);
    const budget = calcBudget(cand);
    const need = visible.reduce((sum, item) => sum + item.expandNeed, 0);
    if (need <= budget) {
      selected = cand;
      break;
    }
  }

  const { visible: selectedVisible, overflow: selectedOverflow } = projectSlice(selected);
  const availForTabs = Math.max(40, Math.floor(calcBudget(selected)));
  const widths = allocateTabWidths(selectedVisible, availForTabs);

  const visible: TopTabLayoutItem[] = selectedVisible.map((item, idx) => ({
    tab: item.tab,
    isActive: item.isActive,
    slotNumber: item.slotNumber,
    minWidth: item.minWidth,
    naturalWidth: item.naturalWidth,
    expandNeed: item.expandNeed,
    width: widths[idx] ?? item.minWidth,
  }));
  const overflow: OverflowTabItem[] = selectedOverflow.map((item) => ({
    tab: item.tab,
    slotNumber: item.slotNumber,
  }));

  return {
    visible,
    overflow,
    visibleCount: visible.length,
    availForTabs,
  };
}

/**
 * Predicts how many top tab slots will be visible after appending a new tab,
 * so single-tab or wide-window tab creation keeps natural append ordering
 * instead of prematurely promoting the new tab into an older slot count.
 */
export function computeVisibleSlotsForNewTab(
  input: Omit<TopTabLayoutInput, "activeTabId"> & {
    newTabTitle?: string;
    newTabColor?: TabSummary["color"];
  }
): number {
  const pendingId = "__daynote_pending_new_tab__";
  const nextTabs: TabSummary[] = [
    ...input.tabs,
    {
      id: pendingId,
      title: input.newTabTitle ?? "便签 99",
      color: input.newTabColor ?? "yellow",
    },
  ];
  return computeTopTabLayout({
    ...input,
    tabs: nextTabs,
    activeTabId: pendingId,
    editingTitle: false,
  }).visibleCount;
}

/**
 * Computes the left offset (relative to the header) for the expanded overflow
 * popover anchored under the `+N` button, clamped inside the header bounds.
 */
export function computeOverflowPopoverLeft(
  anchorLeftInHeader: number,
  headerWidth: number,
  popoverWidth: number,
  viewportPadding = 8
): number {
  const safeAnchor = safeFinite(anchorLeftInHeader, viewportPadding);
  const safeHeader = Math.max(0, safeFinite(headerWidth, 0));
  const safePopover = Math.max(0, safeFinite(popoverWidth, 0));
  const safePad = Math.max(0, safeFinite(viewportPadding, 8));
  const maxLeft = Math.max(safePad, safeHeader - safePopover - safePad);
  return clamp(safeAnchor, safePad, maxLeft);
}

/**
 * Computes the horizontal placement of the transparent hover bridge that spans
 * from the `+N` button down to the popover top edge, keeping it strictly within
 * the button's X span (plus a 3px allowance on each side).
 */
export function computeOverflowBridge(
  anchorLeftInHeader: number,
  anchorWidth: number,
  popoverLeft: number,
  popoverWidth: number
): { bridgeLeft: number; bridgeWidth: number } {
  const safeAnchor = safeFinite(anchorLeftInHeader, 0);
  const safeAnchorW = Math.max(0, safeFinite(anchorWidth, 0));
  const safePopoverL = safeFinite(popoverLeft, 0);
  const safePopoverW = Math.max(0, safeFinite(popoverWidth, 0));
  let bridgeLeft = safeAnchor - safePopoverL - 3;
  let bridgeWidth = safeAnchorW + 6;
  if (bridgeLeft < 0) {
    bridgeWidth += bridgeLeft;
    bridgeLeft = 0;
  }
  if (bridgeLeft + bridgeWidth > safePopoverW) {
    bridgeWidth = Math.max(0, safePopoverW - bridgeLeft);
  }
  return { bridgeLeft, bridgeWidth: Math.max(0, bridgeWidth) };
}

export interface CollapsedOverflowLayout {
  left: number;
  maxWidth: number;
  side: "right" | "left";
}

/**
 * Computes the placement of the collapsed (44px) overflow popover relative to
 * the header, preferring the space right of `+N` and falling back to the left
 * without overlapping the anchor button.
 */
export function computeCollapsedOverflowLayout(
  anchorLeftInHeader: number,
  anchorWidth: number,
  headerWidth: number,
  actionsWidth: number,
  padding = 6
): CollapsedOverflowLayout {
  const safeAnchor = Math.max(0, safeFinite(anchorLeftInHeader, 0));
  const safeAnchorW = Math.max(0, safeFinite(anchorWidth, 0));
  const safeHeader = Math.max(0, safeFinite(headerWidth, 0));
  const safeActions = Math.max(0, safeFinite(actionsWidth, 0));
  const safePad = Math.max(0, safeFinite(padding, 6));
  const rightStart = safeAnchor + safeAnchorW + 4;
  const rightAvail = Math.max(0, safeHeader - safeActions - rightStart - safePad);
  if (rightAvail >= 96) {
    return { left: rightStart, maxWidth: rightAvail, side: "right" };
  }
  const leftAvail = Math.max(0, safeAnchor - safePad - 4);
  if (leftAvail >= rightAvail) {
    return { left: safePad, maxWidth: leftAvail, side: "left" };
  }
  return { left: rightStart, maxWidth: rightAvail, side: "right" };
}
