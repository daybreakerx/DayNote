import { describe, expect, it } from "vitest";
import {
  clampFontSize,
  resolveFontZoomKeyAction,
  resolveWheelFontDelta,
} from "./fontZoom";

describe("fontZoom helpers", () => {
  it("clamps and rounds font sizes within bounds", () => {
    expect(clampFontSize(8, 11, 24)).toBe(11);
    expect(clampFontSize(30, 11, 24)).toBe(24);
    expect(clampFontSize(15.6, 11, 24)).toBe(16);
  });

  it("resolves Ctrl/Cmd + = / - / 0 keyboard actions", () => {
    expect(
      resolveFontZoomKeyAction({
        key: "=",
        code: "Equal",
        ctrlKey: true,
        metaKey: false,
        altKey: false,
      })
    ).toBe("increase");
    expect(
      resolveFontZoomKeyAction({
        key: "+",
        code: "NumpadAdd",
        ctrlKey: false,
        metaKey: true,
        altKey: false,
      })
    ).toBe("increase");
    expect(
      resolveFontZoomKeyAction({
        key: "-",
        code: "Minus",
        ctrlKey: true,
        metaKey: false,
        altKey: false,
      })
    ).toBe("decrease");
    expect(
      resolveFontZoomKeyAction({
        key: "0",
        code: "Digit0",
        ctrlKey: true,
        metaKey: false,
        altKey: false,
      })
    ).toBe("reset");
    expect(
      resolveFontZoomKeyAction({
        key: "=",
        code: "Equal",
        ctrlKey: true,
        metaKey: false,
        altKey: true,
      })
    ).toBeNull();
    expect(
      resolveFontZoomKeyAction({
        key: "=",
        code: "Equal",
        ctrlKey: false,
        metaKey: false,
        altKey: false,
      })
    ).toBeNull();
    expect(
      resolveFontZoomKeyAction({
        key: "0",
        code: "Digit0",
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        isComposing: true,
      })
    ).toBeNull();
  });

  it("resolves Ctrl/Cmd + wheel delta direction", () => {
    expect(
      resolveWheelFontDelta({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        deltaY: -120,
      })
    ).toBe(1);
    expect(
      resolveWheelFontDelta({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        deltaY: 120,
      })
    ).toBe(-1);
    expect(
      resolveWheelFontDelta({
        ctrlKey: true,
        metaKey: false,
        altKey: false,
        deltaY: 0,
      })
    ).toBe(0);
    expect(
      resolveWheelFontDelta({
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        deltaY: -120,
      })
    ).toBeNull();
  });
});
