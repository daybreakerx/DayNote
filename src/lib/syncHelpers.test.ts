import { describe, expect, it } from "vitest";
import {
  SYNC_SPINNER_DELAY_MS,
  buildLocalConflictCopyTitle,
  shouldCreateRemotePullConflictCopy,
} from "./syncHelpers";

describe("syncHelpers", () => {
  it("uses 700ms default spinner delay threshold", () => {
    expect(SYNC_SPINNER_DELAY_MS).toBe(700);
  });

  it("triggers conflict copy only for RemotePull colliding with same note pending save", () => {
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", true, "note-1", "note-1")
    ).toBe(true);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", false, "note-1", "note-1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("RemotePull", true, "note-2", "note-1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy("ExternalWatch", true, "note-1", "note-1")
    ).toBe(false);
    expect(
      shouldCreateRemotePullConflictCopy(undefined, true, "note-1", "note-1")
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
});
