import { describe, expect, it, vi } from "vitest";
import { createSelectionHoldController } from "./selectionHold";

describe("createSelectionHoldController", () => {
  it("holds open while focused with a non-empty selection and releases on copy", () => {
    const events: boolean[] = [];
    const ctrl = createSelectionHoldController((holding) =>
      events.push(holding)
    );

    expect(ctrl.setFocused(true)).toBe(false);
    expect(ctrl.setSelectionKey("0:42")).toBe(true);
    expect(events).toEqual([true]);

    // Copy consumes the current selection so the docked note can auto-hide cleanly.
    expect(ctrl.markCopiedOrCut()).toBe(false);
    expect(events).toEqual([true, false]);

    // Repeating copy or emitting identical selection does not re-trigger hold.
    expect(ctrl.setSelectionKey("0:42")).toBe(false);
    expect(events).toEqual([true, false]);

    // Changing the selection range starts a fresh hold.
    expect(ctrl.setSelectionKey("0:64")).toBe(true);
    expect(events).toEqual([true, false, true]);
  });

  it("releases on blur and does not re-lock on focus until the selection changes", () => {
    const onChange = vi.fn();
    const ctrl = createSelectionHoldController(onChange);

    ctrl.setFocused(true);
    ctrl.setSelectionKey("10:30");
    expect(ctrl.isHolding()).toBe(true);

    ctrl.setFocused(false);
    expect(ctrl.isHolding()).toBe(false);

    // Refocusing with the same stale selection stays released.
    ctrl.setFocused(true);
    expect(ctrl.isHolding()).toBe(false);

    // Selecting a new range re-activates hold.
    ctrl.setSelectionKey("10:35");
    expect(ctrl.isHolding()).toBe(true);
    expect(onChange.mock.calls.map((c) => c[0])).toEqual([true, false, true]);
  });

  it("releases when selection collapses or resets", () => {
    const events: boolean[] = [];
    const ctrl = createSelectionHoldController((holding) =>
      events.push(holding)
    );

    ctrl.setFocused(true);
    ctrl.setSelectionKey("3:15");
    ctrl.setSelectionKey(null);
    expect(ctrl.isHolding()).toBe(false);

    ctrl.setSelectionKey("3:15");
    expect(ctrl.isHolding()).toBe(true);

    ctrl.reset();
    expect(ctrl.isHolding()).toBe(false);
    expect(events).toEqual([true, false, true, false]);
  });
});
