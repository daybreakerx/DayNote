import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  HOVER_INTENT_CONSTANTS,
  buildSafeTriangle,
  createHoverIntentController,
  evaluateSafeTriangleMove,
  isPointInTriangle,
  resolveOverflowClickAction,
} from "./hoverIntent";

describe("isPointInTriangle", () => {
  const a = { x: 0, y: 0 };
  const b = { x: 100, y: 0 };
  const c = { x: 50, y: 100 };

  it("detects points inside and on the edge", () => {
    expect(isPointInTriangle({ x: 50, y: 50 }, a, b, c)).toBe(true);
    expect(isPointInTriangle({ x: 50, y: 0 }, a, b, c)).toBe(true);
  });

  it("rejects points outside", () => {
    expect(isPointInTriangle({ x: 5, y: 90 }, a, b, c)).toBe(false);
    expect(isPointInTriangle({ x: 101, y: 0 }, a, b, c)).toBe(false);
    expect(isPointInTriangle({ x: 50, y: -1 }, a, b, c)).toBe(false);
  });
});

describe("safe triangle evaluation", () => {
  const triangle = buildSafeTriangle(
    { x: 100, y: 40 },
    { left: 40, right: 160, bottom: 200 }
  );

  it("builds padded bottom corners from the popover rect", () => {
    expect(triangle.p0).toEqual({ x: 100, y: 40 });
    expect(triangle.a).toEqual({ x: 30, y: 200 });
    expect(triangle.b).toEqual({ x: 170, y: 200 });
  });

  it("treats downward movement inside the triangle as advancing", () => {
    const result = evaluateSafeTriangleMove(
      { x: 100, y: 70 },
      triangle,
      { maxReachedY: 60, leaveAt: 1000 },
      1100
    );
    expect(result.zone).toBe("advancing");
    expect(result.nextMaxReachedY).toBe(70);
  });

  it("treats micro-step or sideways movement inside the triangle as holding", () => {
    const micro = evaluateSafeTriangleMove(
      { x: 101, y: 60.5 },
      triangle,
      { maxReachedY: 60, leaveAt: 1000 },
      1100
    );
    expect(micro.zone).toBe("holding");
    expect(micro.nextMaxReachedY).toBe(60);

    const slightUp = evaluateSafeTriangleMove(
      { x: 100, y: 50 },
      triangle,
      { maxReachedY: 60, leaveAt: 1000 },
      1100
    );
    expect(slightUp.zone).toBe("holding");
    expect(slightUp.nextMaxReachedY).toBe(60);
  });

  it("rejects points outside the triangle", () => {
    const result = evaluateSafeTriangleMove(
      { x: 20, y: 180 },
      triangle,
      { maxReachedY: 40, leaveAt: 1000 },
      1100
    );
    expect(result.zone).toBe("outside");
    expect(result.nextMaxReachedY).toBe(40);
  });

  it("expires after the total grace window (500ms)", () => {
    const result = evaluateSafeTriangleMove(
      { x: 100, y: 80 },
      triangle,
      { maxReachedY: 60, leaveAt: 1000 },
      1501
    );
    expect(result.zone).toBe("expired");
    expect(result.nextMaxReachedY).toBe(60);
    expect(HOVER_INTENT_CONSTANTS.TRIANGLE_MAX_MS).toBe(500);
  });
});

describe("createHoverIntentController", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("triggers after staying still for about 100-120ms", () => {
    const onTrigger = vi.fn();
    const controller = createHoverIntentController({ onTrigger });
    controller.enter(100, 200);
    vi.advanceTimersByTime(80);
    expect(onTrigger).not.toHaveBeenCalled();
    vi.advanceTimersByTime(40);
    expect(onTrigger).toHaveBeenCalledTimes(1);
    expect(controller.isActive()).toBe(false);
  });

  it("cancels intent when passing through at high speed", () => {
    const onTrigger = vi.fn();
    const controller = createHoverIntentController({ onTrigger });
    controller.enter(0, 0);
    vi.advanceTimersByTime(40);
    controller.move(20, 0); // moved 20px in 40ms -> too fast
    vi.advanceTimersByTime(40);
    controller.move(40, 0);
    vi.advanceTimersByTime(40);
    controller.move(60, 0);
    vi.advanceTimersByTime(80);
    expect(onTrigger).not.toHaveBeenCalled();
    // Once the cursor settles, intent accumulates and triggers.
    vi.advanceTimersByTime(120);
    expect(onTrigger).toHaveBeenCalledTimes(1);
  });

  it("does not trigger when pointer leaves before the dwell threshold", () => {
    const onTrigger = vi.fn();
    const controller = createHoverIntentController({ onTrigger });
    controller.enter(10, 10);
    vi.advanceTimersByTime(60);
    controller.leave();
    vi.advanceTimersByTime(400);
    expect(onTrigger).not.toHaveBeenCalled();
  });

  it("cancel stops pending intent", () => {
    const onTrigger = vi.fn();
    const controller = createHoverIntentController({ onTrigger });
    controller.enter(10, 10);
    vi.advanceTimersByTime(40);
    controller.cancel();
    vi.advanceTimersByTime(400);
    expect(onTrigger).not.toHaveBeenCalled();
  });
});

describe("resolveOverflowClickAction", () => {
  it("opens pinned when closed", () => {
    expect(resolveOverflowClickAction("closed", 0, 1000)).toBe("open-pinned");
  });

  it("upgrades hover -> pinned inside the 350ms window", () => {
    expect(resolveOverflowClickAction("hover", 1000, 1200)).toBe("upgrade-pinned");
    expect(resolveOverflowClickAction("hover", 1000, 1349)).toBe("upgrade-pinned");
  });

  it("closes when hover is older than 350ms or already pinned", () => {
    expect(resolveOverflowClickAction("hover", 1000, 1350)).toBe("close");
    expect(resolveOverflowClickAction("pinned", 1000, 1100)).toBe("close");
  });
});
