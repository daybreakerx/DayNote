import { describe, expect, it } from "vitest";
import type { TabSummary } from "../types/note";
import {
  TAB_LAYOUT_CONSTANTS,
  allocateTabWidths,
  computeCollapsedOverflowLayout,
  computeOverflowBridge,
  computeOverflowPopoverLeft,
  computeTopTabLayout,
  computeVisibleSlotsForNewTab,
  measureTabTitleWidth,
} from "./tabLayout";

const makeTabs = (titles: string[]): TabSummary[] =>
  titles.map((title, idx) => ({
    id: `t${idx}`,
    title,
    color: "yellow" as const,
  }));

const SAMPLE_TITLES = [
  "项目需求池",
  "待办",
  "DayNote TODO",
  "内容选题",
  "API",
];

const measure = (title: string, isActive: boolean): number => {
  let total = 0;
  for (const ch of title) {
    total += (ch.codePointAt(0) ?? 0) >= 0x2e80 ? 12 : 6.8;
  }
  return Math.ceil(isActive ? total * 1.04 : total);
};

const headerWidthForWindow = (windowWidth: number): number => windowWidth - 14;

describe("computeTopTabLayout", () => {
  it("returns the single tab untouched", () => {
    const tabs = makeTabs(["唯一便签"]);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 306,
      docked: false,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(1);
    expect(layout.overflow).toHaveLength(0);
    expect(layout.visible[0].slotNumber).toBe(1);
    expect(layout.visible[0].isActive).toBe(true);
  });

  it("expands all 5 tabs in a wide (680px) window with reserved drag space", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(680),
      docked: false,
      measureText: measure,
    });
    expect(layout.visibleCount).toBe(5);
    expect(layout.overflow).toHaveLength(0);
    expect(layout.visible.map((item) => item.slotNumber)).toEqual([1, 2, 3, 4, 5]);
    // Budget: 666 - 96 - 10 - 20 - 24 - 24 = 492
    expect(layout.availForTabs).toBe(492);
    const total = layout.visible.reduce((sum, item) => sum + item.width, 0);
    expect(total).toBeLessThanOrEqual(layout.availForTabs);
    // Water-fill never shrinks a tab below its natural width and never exceeds the longest.
    for (const item of layout.visible) {
      expect(item.width).toBeGreaterThanOrEqual(Math.round(item.naturalWidth));
      expect(item.width).toBeLessThanOrEqual(118);
    }
  });

  it("keeps strictly equal widths (capped at 152px) when width is abundant", () => {
    const tabs = makeTabs(["项目需求池", "待办", "API"]);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 666,
      docked: false,
      measureText: measure,
    });
    expect(layout.visibleCount).toBe(3);
    expect(layout.visible.map((item) => item.width)).toEqual([152, 152, 152]);
    expect(TAB_LAYOUT_CONSTANTS.MAX_TAB_WIDTH_PX).toBe(152);
  });

  it("keeps only the active tab complete instead of cramping truncated tabs in a 320px window", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(320),
      docked: false,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(1);
    expect(layout.visible[0].tab.id).toBe("t0");
    expect(layout.visible[0].width).toBeGreaterThanOrEqual(layout.visible[0].naturalWidth);
    expect(layout.overflow.map((item) => item.tab.id)).toEqual(["t1", "t2", "t3", "t4"]);
    expect(layout.availForTabs).toBe(130);
  });

  it("shows 2 complete tabs instead of 3 truncated tabs in a ~385px window", () => {
    const tabs = makeTabs(["新便签 1", "新便签 2", "新便签 3", "新便签 4"]);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(385),
      docked: false,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(2);
    expect(layout.overflow).toHaveLength(2);
    for (const item of layout.visible) {
      expect(item.width).toBeGreaterThanOrEqual(item.naturalWidth);
    }
  });

  it("keeps 1 complete active tab in a 320px docked window (extra Lock button budget)", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(320),
      docked: true,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(1);
    expect(layout.availForTabs).toBe(106);
    expect(layout.visible[0].width).toBeLessThanOrEqual(106);
    expect(layout.visible[0].width).toBeGreaterThanOrEqual(76);
  });

  it("degrades to 1 active tab + overflow in a 240px window", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(240),
      docked: false,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(1);
    expect(layout.visible[0].tab.id).toBe("t0");
    expect(layout.overflow.map((item) => item.slotNumber)).toEqual([2, 3, 4, 5]);
    expect(layout.availForTabs).toBe(50);
    expect(layout.visible[0].width).toBeLessThanOrEqual(50);
    expect(layout.visible[0].width).toBeGreaterThanOrEqual(32);
  });

  it("expands 3 readable tabs in a 500px window instead of cramping 4", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: headerWidthForWindow(500),
      docked: false,
      measureText: measure,
    });
    expect(layout.visible).toHaveLength(3);
    expect(layout.overflow.map((item) => item.slotNumber)).toEqual([4, 5]);
    expect(layout.availForTabs).toBe(302);
    const total = layout.visible.reduce((sum, item) => sum + item.width, 0);
    expect(total).toBe(302);
  });

  it("projects an active overflow tab into the visible slice while keeping true slot numbers", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const layout = computeTopTabLayout({
      tabs,
      activeTabId: "t3",
      headerContentWidth: headerWidthForWindow(400),
      docked: false,
      measureText: measure,
    });
    expect(layout.visible.map((item) => item.tab.id)).toEqual(["t0", "t3"]);
    expect(layout.visible.map((item) => item.slotNumber)).toEqual([1, 4]);
    expect(layout.visible[1].isActive).toBe(true);
    expect(layout.overflow.map((item) => item.tab.id)).toEqual(["t1", "t2", "t4"]);
    expect(layout.overflow.map((item) => item.slotNumber)).toEqual([2, 3, 5]);
  });

  it("uses a wider min width while inline-editing the active title", () => {
    const tabs = makeTabs(["待办", "项目需求池"]);
    const normal = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 380,
      docked: false,
      measureText: measure,
    });
    const editing = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 380,
      docked: false,
      editingTitle: true,
      measureText: measure,
    });
    expect(editing.visible[0].minWidth).toBe(112);
    expect(editing.visible[0].width).toBeGreaterThanOrEqual(normal.visible[0].width);
  });

  it("scales widths monotonically without jumps while resizing", () => {
    const tabs = makeTabs(["项目需求池", "待办"]);
    let prev = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 345,
      docked: false,
      measureText: measure,
    });
    expect(prev.visible).toHaveLength(2);
    for (let headerWidth = 346; headerWidth <= 660; headerWidth += 1) {
      const next = computeTopTabLayout({
        tabs,
        activeTabId: "t0",
        headerContentWidth: headerWidth,
        docked: false,
        measureText: measure,
      });
      expect(next.visible).toHaveLength(2);
      const total = next.visible.reduce((sum, item) => sum + item.width, 0);
      expect(total).toBeLessThanOrEqual(next.availForTabs);
      for (let i = 0; i < 2; i += 1) {
        expect(next.visible[i].width).toBeGreaterThanOrEqual(prev.visible[i].width);
        expect(next.visible[i].width - prev.visible[i].width).toBeLessThanOrEqual(2);
      }
      prev = next;
    }
    // Reaches the equal-width wide state.
    expect(prev.visible[0].width).toBe(prev.visible[1].width);
    expect(prev.visible[0].width).toBe(152);
  });

  it("keeps drag space when action buttons expand (docked reserves more budget)", () => {
    const tabs = makeTabs(SAMPLE_TITLES);
    const undocked = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 486,
      docked: false,
      measureText: measure,
    });
    const docked = computeTopTabLayout({
      tabs,
      activeTabId: "t0",
      headerContentWidth: 486,
      docked: true,
      measureText: measure,
    });
    expect(docked.availForTabs).toBeLessThanOrEqual(undocked.availForTabs);
    expect(docked.visibleCount).toBeLessThanOrEqual(undocked.visibleCount);
    expect(docked.visibleCount).toBe(2);
    expect(undocked.visibleCount).toBe(3);
  });
});

describe("allocateTabWidths", () => {
  it("splits width equally in the wide state with a 152px cap", () => {
    const widths = allocateTabWidths(
      [
        { naturalWidth: 80, minWidth: 68 },
        { naturalWidth: 100, minWidth: 68 },
        { naturalWidth: 120, minWidth: 68 },
      ],
      900
    );
    expect(widths).toEqual([152, 152, 152]);
  });

  it("allocates exact pixels in the transition state", () => {
    const widths = allocateTabWidths(
      [
        { naturalWidth: 120, minWidth: 68 },
        { naturalWidth: 60, minWidth: 48 },
      ],
      200
    );
    expect(widths.reduce((a, b) => a + b, 0)).toBe(200);
    expect(widths[0]).toBeGreaterThanOrEqual(120);
    expect(widths[1]).toBeGreaterThanOrEqual(60);
  });

  it("drains by remaining text width so active tab never gets fewer chars than inactive", () => {
    const widths = allocateTabWidths(
      [
        { naturalWidth: 132, minWidth: 76, chromePx: 52, isActive: true },
        { naturalWidth: 114, minWidth: 56, chromePx: 34, isActive: false },
      ],
      226
    );
    expect(widths.reduce((a, b) => a + b, 0)).toBe(226);
    const activeText = widths[0] - 52;
    const inactiveText = widths[1] - 34;
    expect(activeText).toBeGreaterThanOrEqual(inactiveText);
  });

  it("drains widest tabs down to their minimums in the compact state", () => {
    const widths = allocateTabWidths(
      [
        { naturalWidth: 150, minWidth: 68 },
        { naturalWidth: 90, minWidth: 48 },
      ],
      140
    );
    expect(widths.reduce((a, b) => a + b, 0)).toBe(140);
    expect(widths[0]).toBeGreaterThanOrEqual(68);
    expect(widths[1]).toBeGreaterThanOrEqual(48);
  });

  it("compresses proportionally with a floor when even minimums do not fit", () => {
    const widths = allocateTabWidths(
      [
        { naturalWidth: 150, minWidth: 68 },
        { naturalWidth: 120, minWidth: 48 },
      ],
      92
    );
    expect(widths.reduce((a, b) => a + b, 0)).toBeLessThanOrEqual(92);
    for (const w of widths) {
      expect(w).toBeGreaterThanOrEqual(32);
      expect(w).toBeLessThanOrEqual(92);
    }
    expect(widths[0]).toBeGreaterThan(widths[1]);

    const single = allocateTabWidths(
      [{ naturalWidth: 111, minWidth: 68 }],
      50
    );
    expect(single[0]).toBeLessThanOrEqual(50);
    expect(single[0]).toBeGreaterThanOrEqual(32);
  });
});

describe("overflow popover anchoring", () => {
  it("aligns under the +N button and clamps to header bounds", () => {
    expect(computeOverflowPopoverLeft(20, 306, 216, 8)).toBe(20);
    expect(computeOverflowPopoverLeft(200, 306, 216, 8)).toBe(82);
    expect(computeOverflowPopoverLeft(-10, 306, 216, 8)).toBe(8);
    expect(computeOverflowPopoverLeft(100, 226, 216, 8)).toBe(8);
  });

  it("computes the hover bridge strictly within the +N button X span", () => {
    const bridge = computeOverflowBridge(180, 34, 82, 216);
    expect(bridge.bridgeLeft).toBe(180 - 82 - 3);
    expect(bridge.bridgeWidth).toBe(34 + 6);
    expect(bridge.bridgeLeft).toBeGreaterThanOrEqual(0);
    expect(bridge.bridgeLeft + bridge.bridgeWidth).toBeLessThanOrEqual(216);
  });

  it("clamps the bridge when the anchor sits near a popover edge", () => {
    const leftClamped = computeOverflowBridge(10, 30, 40, 216);
    expect(leftClamped.bridgeLeft).toBe(0);
    expect(leftClamped.bridgeWidth).toBe(Math.max(0, 30 + 6 - 33));
    const rightClamped = computeOverflowBridge(210, 40, 0, 216);
    expect(rightClamped.bridgeLeft + rightClamped.bridgeWidth).toBeLessThanOrEqual(216);
    expect(rightClamped.bridgeWidth).toBeGreaterThanOrEqual(0);
  });

  it("places the collapsed popover to the right of +N when space allows", () => {
    const layout = computeCollapsedOverflowLayout(220, 42, 666, 54, 6);
    expect(layout.side).toBe("right");
    expect(layout.left).toBe(220 + 42 + 4);
    expect(layout.maxWidth).toBe(666 - 54 - layout.left - 6);
    expect(layout.left + layout.maxWidth).toBeLessThanOrEqual(666 - 54 - 6);
  });

  it("falls back to the left of +N without covering the button or actions", () => {
    const layout = computeCollapsedOverflowLayout(180, 42, 306, 54, 6);
    expect(layout.side).toBe("left");
    expect(layout.left).toBe(6);
    expect(layout.left + layout.maxWidth).toBeLessThanOrEqual(180 - 4);
    expect(layout.maxWidth).toBeGreaterThanOrEqual(80);
  });
});

describe("measureTabTitleWidth", () => {
  it("returns a positive deterministic width in non-DOM environments", () => {
    const short = measureTabTitleWidth("待办", false);
    const long = measureTabTitleWidth("项目需求池", false);
    const bold = measureTabTitleWidth("待办", true);
    expect(short).toBeGreaterThan(0);
    expect(long).toBeGreaterThan(short);
    expect(bold).toBeGreaterThanOrEqual(short);
  });
});

describe("computeVisibleSlotsForNewTab", () => {
  it("returns 2 when growing a single note into two tabs on a roomier window", () => {
    const slots = computeVisibleSlotsForNewTab({
      tabs: makeTabs(["项目需求池"]),
      headerContentWidth: headerWidthForWindow(420),
      docked: false,
      measureText: measure,
    });
    expect(slots).toBe(2);
  });

  it("returns 1 on a narrow 320px window when adding a 2nd tab would truncate both", () => {
    const slots = computeVisibleSlotsForNewTab({
      tabs: makeTabs(["项目需求池"]),
      headerContentWidth: headerWidthForWindow(320),
      docked: false,
      measureText: measure,
    });
    expect(slots).toBe(1);
  });

  it("predicts 3 slots on a wide window when adding a 3rd tab", () => {
    const slots = computeVisibleSlotsForNewTab({
      tabs: makeTabs(["项目需求池", "待办"]),
      headerContentWidth: headerWidthForWindow(680),
      docked: false,
      measureText: measure,
    });
    expect(slots).toBe(3);
  });

  it("keeps 1 slot on a narrow 320px window when adding a 3rd tab", () => {
    const slots = computeVisibleSlotsForNewTab({
      tabs: makeTabs(["项目需求池", "待办"]),
      headerContentWidth: headerWidthForWindow(320),
      docked: false,
      measureText: measure,
    });
    expect(slots).toBe(1);
  });

  it("handles NaN/Infinity inputs and narrow left anchor without overlapping buttons (S-35)", async () => {
    const {
      allocateTabWidths,
      computeCollapsedOverflowLayout,
      computeOverflowBridge,
      computeOverflowPopoverLeft,
    } = await import("./tabLayout");

    expect(
      allocateTabWidths([{ naturalWidth: Number.NaN, minWidth: Number.POSITIVE_INFINITY }], Number.NaN)
    ).toEqual([0]);
    expect(
      Number.isFinite(computeOverflowPopoverLeft(Number.NaN, Number.POSITIVE_INFINITY, 120))
    ).toBe(true);
    const bridge = computeOverflowBridge(Number.NaN, Number.POSITIVE_INFINITY, 10, 120);
    expect(Number.isFinite(bridge.bridgeLeft)).toBe(true);
    expect(Number.isFinite(bridge.bridgeWidth)).toBe(true);

    // Anchor only 50px from left edge; right side has 70px (< 96px threshold) and left side has 40px.
    // Must never force leftWidth=80 and overlap the anchor button.
    const layout = computeCollapsedOverflowLayout(50, 28, 220, 62, 6);
    if (layout.side === "left") {
      expect(layout.left + layout.maxWidth).toBeLessThanOrEqual(50);
    } else {
      expect(layout.left).toBeGreaterThanOrEqual(50 + 28);
    }
  });
});
