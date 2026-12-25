import { describe, expect, it } from "vitest";
import { shouldStackAccountMeta } from "./AccountSettingsPanel";

describe("shouldStackAccountMeta", () => {
  it("keeps email and expiry on one line when total width fits container", () => {
    expect(shouldStackAccountMeta(140, 10, 110, 300)).toBe(false);
    expect(shouldStackAccountMeta(140, 10, 110, 260)).toBe(false);
  });

  it("stacks email and expiry onto two lines when total width exceeds container", () => {
    expect(shouldStackAccountMeta(140, 10, 110, 259)).toBe(true);
    expect(shouldStackAccountMeta(180, 10, 120, 220)).toBe(true);
  });

  it("does not stack when only one segment has width or container is not measured yet", () => {
    expect(shouldStackAccountMeta(0, 0, 110, 200)).toBe(false);
    expect(shouldStackAccountMeta(140, 0, 0, 200)).toBe(false);
    expect(shouldStackAccountMeta(0, 0, 250, 200)).toBe(false);
    expect(shouldStackAccountMeta(250, 0, 0, 200)).toBe(false);
    expect(shouldStackAccountMeta(140, 10, 110, 0)).toBe(false);
  });
});
