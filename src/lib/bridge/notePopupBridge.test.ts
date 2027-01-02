import { beforeEach, describe, expect, it } from "vitest";
import {
  notePopupBridge,
  type NotePopupAction,
  type NotePopupClosedPayload,
  type NotePopupStatePayload,
  type OverflowTabsPopupPayload,
  parseMockNotePopupWidth,
  resetMockNotePopupStateForTests,
  resolveMockNotePopupState,
} from "./notePopupBridge";

describe("notePopupBridge browser mock states", () => {
  beforeEach(() => {
    resetMockNotePopupStateForTests();
  });

  it("returns null when mockKind is absent or unrecognized", () => {
    expect(resolveMockNotePopupState("")).toBeNull();
    expect(resolveMockNotePopupState("?view=note-popup")).toBeNull();
    expect(
      resolveMockNotePopupState("?view=note-popup&mockKind=unknown")
    ).toBeNull();
  });

  it("resolves all four mockKind states in light and dark themes", () => {
    const moreLight = resolveMockNotePopupState(
      "?view=note-popup&mockKind=more-menu&theme=light"
    );
    expect(moreLight?.kind).toBe("more-menu");
    expect(moreLight?.focus).toBe(true);
    expect(moreLight?.payload.color).toBe("yellow");

    const moreDark = resolveMockNotePopupState(
      "?view=note-popup&mockKind=more_menu&theme=dark&multiTab=false"
    );
    expect(moreDark?.kind).toBe("more-menu");
    expect(moreDark?.payload.color).toBe("graphite");
    if (moreDark?.kind === "more-menu" && "isMultiTab" in moreDark.payload) {
      expect(moreDark.payload.isMultiTab).toBe(false);
    }

    const guide = resolveMockNotePopupState(
      "?view=note-popup&mockKind=welcome-guide&color=mint"
    );
    expect(guide?.kind).toBe("welcome-guide");
    expect(guide?.payload.color).toBe("mint");

    const alertZh = resolveMockNotePopupState(
      "?view=note-popup&mockKind=sync-alert&theme=dark&lang=zh-CN"
    );
    expect(alertZh?.kind).toBe("sync-alert");
    expect(alertZh?.payload.color).toBe("graphite");
    if (alertZh?.kind === "sync-alert" && "alert" in alertZh.payload) {
      expect(alertZh.payload.alert.primaryAction).toBe("open_account");
      expect(alertZh.payload.alert.title).toContain("登录");
    }

    const alertEn = resolveMockNotePopupState(
      "?view=note-popup&mockKind=sync-alert&theme=light&lang=en"
    );
    if (alertEn?.kind === "sync-alert" && "alert" in alertEn.payload) {
      expect(alertEn.payload.alert.title).toBe("Sign-in expired");
    }

    const overflow = resolveMockNotePopupState(
      "?view=note-popup&mockKind=overflow-tabs&theme=dark"
    );
    expect(overflow?.kind).toBe("overflow-tabs");
    expect(overflow?.payload.color).toBe("graphite");
    if (overflow?.kind === "overflow-tabs" && "tabs" in overflow.payload) {
      expect(overflow.payload.tabs.length).toBeGreaterThanOrEqual(3);
    }
  });

  it("parses and clamps optional mock popup width", () => {
    expect(parseMockNotePopupWidth("?view=note-popup")).toBeNull();
    expect(parseMockNotePopupWidth("?width=abc")).toBeNull();
    expect(parseMockNotePopupWidth("?width=200")).toBe(200);
    expect(parseMockNotePopupWidth("?width=80")).toBe(160);
    expect(parseMockNotePopupWidth("?width=999")).toBe(480);
  });

  it("handles interactive mock actions, resize notifications, and hide cleanly", async () => {
    const stateUpdates: NotePopupStatePayload[] = [];
    const actions: NotePopupAction[] = [];
    const closes: NotePopupClosedPayload[] = [];
    const heights: number[] = [];

    const unsubState = await notePopupBridge.subscribeState((next) => {
      stateUpdates.push(next);
    });
    const unsubAction = await notePopupBridge.subscribeAction((action) => {
      actions.push(action);
    });
    const unsubClosed = await notePopupBridge.subscribeClosed((closed) => {
      closes.push(closed);
    });
    const unsubResize = notePopupBridge.subscribeMockResize((h) => {
      heights.push(h);
    });

    await notePopupBridge.show({
      kind: "overflow-tabs",
      anchorX: 0,
      anchorY: 0,
      anchorWidth: 24,
      anchorHeight: 24,
      align: "end",
      width: 200,
      height: 220,
      focus: false,
      payload: {
        color: "yellow",
        tabs: [
          { tab: { id: "t1", title: "Tab One", color: "sky" }, slotNumber: 2 },
          { tab: { id: "t2", title: "Tab Two", color: "mint" }, slotNumber: 3 },
        ],
        newNoteTabShortcut: "Ctrl+T",
      },
    });

    await notePopupBridge.emitAction("note-mock-1", {
      type: "change-color",
      color: "graphite",
    });
    await notePopupBridge.emitAction("note-mock-1", {
      type: "close-tab",
      noteId: "t1",
    });
    await notePopupBridge.resizeHeight(248);
    await notePopupBridge.hide();

    const finalState = await notePopupBridge.getState();
    expect(finalState).not.toBeNull();
    expect(finalState?.payload.color).toBe("graphite");
    if (finalState?.kind === "overflow-tabs" && "tabs" in finalState.payload) {
      expect((finalState.payload as OverflowTabsPopupPayload).tabs).toHaveLength(
        1
      );
    }
    expect(actions.map((a) => a.type)).toEqual(["change-color", "close-tab"]);
    expect(heights).toEqual([248]);
    expect(closes).toEqual([
      { ownerLabel: "note-mock-1", kind: "overflow-tabs" },
    ]);
    expect(stateUpdates.length).toBeGreaterThanOrEqual(3);

    unsubState();
    unsubAction();
    unsubClosed();
    unsubResize();
  });
});
