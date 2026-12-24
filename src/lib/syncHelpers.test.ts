import { setLocale } from "./i18n";
setLocale("zh-CN");
import { describe, expect, it } from "vitest";
import {
  SYNC_SPINNER_DELAY_MS,
  buildLocalConflictCopyTitle,
  isFeatureFlagEnabled,
  shouldCreateRemotePullConflictCopy,
} from "./syncHelpers";

describe("syncHelpers", () => {
  it("uses 700ms default spinner delay threshold", () => {
    expect(SYNC_SPINNER_DELAY_MS).toBe(700);
  });

  it("triggers conflict copy only for RemotePull body updates colliding with different pending content", () => {
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", "remote-v2", "local-v1")
    ).toBe(true);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", "remote-v2", null)
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", "local-v1", "local-v1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", undefined, "local-v1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", null, "local-v1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("ExternalWatch", "remote-v2", "local-v1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy(undefined, "remote-v2", "local-v1")
    ).toBe(false);
  });

  it("formats readable conflict copy titles with fallback for empty titles", () => {
    expect(buildLocalConflictCopyTitle("周会纪要")).toMatch(
      /^周会纪要 \(本地编辑冲突 \d{4}-\d{2}-\d{2} \d{4}\)$/
    );
    expect(buildLocalConflictCopyTitle("   ")).toMatch(
      /^未命名便签 \(本地编辑冲突 \d{4}-\d{2}-\d{2} \d{4}\)$/
    );
  });

  it("keeps conflict copy titles within 120 chars for maximum-length titles", () => {
    const longTitle = "长".repeat(120);
    const title = buildLocalConflictCopyTitle(
      longTitle,
      [],
      new Date("2026-12-23T12:00:00")
    );
    expect(Array.from(title).length).toBeLessThanOrEqual(120);
    expect(title.startsWith("长".repeat(80) + " (本地编辑冲突 ")).toBe(true);
  });

  it("avoids duplicate titles on repeated conflicts within the same minute", () => {
    const now = new Date("2026-12-23T12:34:56");
    const first = buildLocalConflictCopyTitle("周会纪要", [], now);
    const second = buildLocalConflictCopyTitle("周会纪要", [first], now);
    const third = buildLocalConflictCopyTitle(
      "周会纪要",
      [first.toUpperCase(), second],
      now
    );
    expect(second).not.toBe(first);
    expect(third).not.toBe(first);
    expect(third).not.toBe(second);
    expect(new Set([first, second, third]).size).toBe(3);
  });
  it("reads feature flags safely with fallback when missing or logged out", () => {
    expect(isFeatureFlagEnabled(undefined, "beta_editor")).toBe(false);
    expect(isFeatureFlagEnabled(null, "beta_editor", true)).toBe(true);
    expect(isFeatureFlagEnabled({}, "beta_editor")).toBe(false);
    expect(isFeatureFlagEnabled({ beta_editor: true }, "beta_editor")).toBe(true);
    expect(isFeatureFlagEnabled({ beta_editor: false }, "beta_editor", true)).toBe(false);
  });
});
