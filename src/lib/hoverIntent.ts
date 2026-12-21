/**
 * Hover-intent helpers for the `+N` overflow button: velocity gating,
 * click-to-pin resolution and the safe-triangle geometry used while the cursor
 * travels from the button down into the popover.
 */

export interface Point {
  x: number;
  y: number;
}

export const HOVER_INTENT_CONSTANTS = {
  POLL_INTERVAL_MS: 40,
  MOVE_TOLERANCE_PX: 6,
  STABLE_MS: 100,
  TYPING_QUIET_MS: 600,
  COOLDOWN_MS: 250,
  PIN_WINDOW_MS: 350,
  TRIANGLE_MAX_MS: 500,
  TRIANGLE_HOLD_MS: 240,
  TRIANGLE_LEAVE_GRACE_MS: 90,
  LEAVE_FALLBACK_MS: 120,
  POPOVER_LEAVE_MS: 100,
} as const;

/** Returns true when `p` lies inside (or on the edge of) triangle ABC. */
export function isPointInTriangle(p: Point, a: Point, b: Point, c: Point): boolean {
  const sign = (p1: Point, p2: Point, p3: Point): number =>
    (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y);
  const d1 = sign(p, a, b);
  const d2 = sign(p, b, c);
  const d3 = sign(p, c, a);
  const hasNeg = d1 < 0 || d2 < 0 || d3 < 0;
  const hasPos = d1 > 0 || d2 > 0 || d3 > 0;
  return !(hasNeg && hasPos);
}

export interface SafeTriangle {
  p0: Point; // pointer leave position on the button
  a: Point; // popover bottom-left (padded)
  b: Point; // popover bottom-right (padded)
}

export interface SafeTriangleState {
  maxReachedY: number;
  leaveAt: number;
}

/** Builds the safe triangle from the button leave point down to the popover bottom corners. */
export function buildSafeTriangle(
  leavePoint: Point,
  popoverRect: { left: number; right: number; bottom: number }
): SafeTriangle {
  return {
    p0: { x: leavePoint.x, y: leavePoint.y },
    a: { x: popoverRect.left - 10, y: popoverRect.bottom },
    b: { x: popoverRect.right + 10, y: popoverRect.bottom },
  };
}

export interface SafeTriangleMoveResult {
  zone: "advancing" | "holding" | "outside" | "expired";
  nextMaxReachedY: number;
}

/**
 * Evaluates a pointer move while waiting for the cursor to reach the popover.
 * - `expired`: exceeded the total max grace window.
 * - `outside`: cursor left the safe triangle corridor.
 * - `advancing`: inside the triangle and moving strictly downward (extends hold timer).
 * - `holding`: inside the triangle with micro-step / sideways motion (keep listening, do not extend timer).
 */
export function evaluateSafeTriangleMove(
  point: Point,
  triangle: SafeTriangle,
  state: SafeTriangleState,
  now: number,
  maxMs: number = HOVER_INTENT_CONSTANTS.TRIANGLE_MAX_MS
): SafeTriangleMoveResult {
  if (now - state.leaveAt > maxMs) {
    return { zone: "expired", nextMaxReachedY: state.maxReachedY };
  }
  if (!isPointInTriangle(point, triangle.p0, triangle.a, triangle.b)) {
    return { zone: "outside", nextMaxReachedY: state.maxReachedY };
  }
  if (point.y > state.maxReachedY + 1) {
    return { zone: "advancing", nextMaxReachedY: point.y };
  }
  return { zone: "holding", nextMaxReachedY: state.maxReachedY };
}

export interface HoverIntentOptions {
  pollIntervalMs?: number;
  moveTolerancePx?: number;
  stableMs?: number;
  onTrigger: () => void;
}

export interface HoverIntentController {
  /** Call on pointerenter with the entry coordinates. */
  enter(x: number, y: number): void;
  /** Call on pointermove with the latest coordinates. */
  move(x: number, y: number): void;
  /** Call on pointerleave to cancel pending intent. */
  leave(): void;
  /** Cancel any pending sampling (e.g. when opened/closed externally). */
  cancel(): void;
  isActive(): boolean;
}

/**
 * Velocity-gated dwell detector: triggers once the pointer stays within
 * `moveTolerancePx` per sampling interval for at least `stableMs`.
 */
export function createHoverIntentController(
  options: HoverIntentOptions
): HoverIntentController {
  const pollIntervalMs = options.pollIntervalMs ?? HOVER_INTENT_CONSTANTS.POLL_INTERVAL_MS;
  const moveTolerancePx = options.moveTolerancePx ?? HOVER_INTENT_CONSTANTS.MOVE_TOLERANCE_PX;
  const stableMs = options.stableMs ?? HOVER_INTENT_CONSTANTS.STABLE_MS;

  let timer: ReturnType<typeof setInterval> | null = null;
  let lastX = 0;
  let lastY = 0;
  let prevX = 0;
  let prevY = 0;
  let stable = 0;
  let active = false;

  const stop = () => {
    if (timer !== null) {
      clearInterval(timer);
      timer = null;
    }
    active = false;
  };

  const tick = () => {
    const dist = Math.hypot(lastX - prevX, lastY - prevY);
    if (dist > moveTolerancePx) {
      stable = 0;
    } else {
      stable += pollIntervalMs;
    }
    prevX = lastX;
    prevY = lastY;
    if (stable >= stableMs) {
      stop();
      options.onTrigger();
    }
  };

  return {
    enter(x: number, y: number) {
      stop();
      active = true;
      lastX = x;
      lastY = y;
      prevX = x;
      prevY = y;
      stable = 0;
      timer = setInterval(tick, pollIntervalMs);
    },
    move(x: number, y: number) {
      if (!active) return;
      lastX = x;
      lastY = y;
    },
    leave() {
      stop();
    },
    cancel() {
      stop();
    },
    isActive() {
      return active;
    },
  };
}

export type OverflowOpenMode = "closed" | "hover" | "pinned";
export type OverflowClickAction = "open-pinned" | "upgrade-pinned" | "close";

/**
 * Resolves what clicking `+N` should do based on the current mode and how long
 * ago it opened. A quick click right after hover-open pins it instead of
 * immediately closing it.
 */
export function resolveOverflowClickAction(
  mode: OverflowOpenMode,
  openedAt: number,
  now: number,
  pinWindowMs: number = HOVER_INTENT_CONSTANTS.PIN_WINDOW_MS
): OverflowClickAction {
  if (mode === "closed") return "open-pinned";
  if (mode === "hover" && now - openedAt < pinWindowMs) return "upgrade-pinned";
  return "close";
}
