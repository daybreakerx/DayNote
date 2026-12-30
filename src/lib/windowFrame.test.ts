import { createElement, isValidElement } from "react";
import { describe, expect, it } from "vitest";
import { Win10FrameWrapper } from "./windowFrame";

describe("Win10FrameWrapper", () => {
  it("always returns a stable wrapper div so toggling win10Frame never unmounts children", () => {
    const child = createElement("div", { id: "doc-root" }, "content");

    const windowed = Win10FrameWrapper({ win10Frame: true, children: child });
    const maximized = Win10FrameWrapper({ win10Frame: false, children: child });

    expect(isValidElement(windowed)).toBe(true);
    expect(isValidElement(maximized)).toBe(true);
    if (!isValidElement<{ className?: string; children?: unknown }>(windowed)) {
      throw new Error("Expected React element for windowed state");
    }
    if (!isValidElement<{ className?: string; children?: unknown }>(maximized)) {
      throw new Error("Expected React element for maximized state");
    }

    // Identical root element type ("div") preserves child component instances across maximize/restore.
    expect(windowed.type).toBe("div");
    expect(maximized.type).toBe("div");
    expect(windowed.props.children).toBe(child);
    expect(maximized.props.children).toBe(child);
    expect(windowed.props.className).toContain("h-full w-full");
    expect(windowed.props.className).not.toContain("w-screen");
    expect(windowed.props.className).not.toContain("h-screen");
    expect(windowed.props.className).toContain("p-2");
    expect(maximized.props.className).toContain("h-full w-full");
    expect(maximized.props.className).not.toContain("p-2");
  });
});
