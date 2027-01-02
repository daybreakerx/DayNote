import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLocale } from "../../lib/i18n";
import type { StickySyncAlert } from "../../lib/syncAlert";
import { NOTE_COLORS, NOTE_THEMES } from "../../types/note";
import { NoteMoreMenuContent } from "./NoteMoreMenuContent";
import { NoteSyncAlertCard } from "./NoteSyncAlertCard";
import { NoteWelcomeGuideCard } from "./NoteWelcomeGuideCard";
import {
  createConfirmDeleteController,
  DEFAULT_CONFIRM_DELETE_TIMEOUT_MS,
} from "./useConfirmDelete";

const SAMPLE_SYNC_ALERT: StickySyncAlert = {
  kind: "auth_expired",
  alertKey: "auth_expired:test",
  title: "Sign-in expired",
  description: "Your cloud session expired. Please sign in again to resume sync.",
  primaryActionLabel: "Sign in again",
  primaryAction: "open_account",
};

describe("createConfirmDeleteController (useConfirmDelete core)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("requires two clicks within timeout to invoke onConfirm and resets afterwards", () => {
    const states: boolean[] = [];
    const onConfirm = vi.fn();
    const ctrl = createConfirmDeleteController({
      timeoutMs: 3000,
      onChange: (armed) => states.push(armed),
    });

    expect(ctrl.isArmed()).toBe(false);

    // First click arms confirmation without deleting
    expect(ctrl.trigger(onConfirm)).toBe(false);
    expect(ctrl.isArmed()).toBe(true);
    expect(onConfirm).not.toHaveBeenCalled();

    // Second click within timeout confirms and resets
    vi.advanceTimersByTime(1500);
    expect(ctrl.trigger(onConfirm)).toBe(true);
    expect(ctrl.isArmed()).toBe(false);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(states).toEqual([true, false]);

    // Subsequent click arms again instead of immediately deleting
    expect(ctrl.trigger(onConfirm)).toBe(false);
    expect(ctrl.isArmed()).toBe(true);
    expect(onConfirm).toHaveBeenCalledTimes(1);

    ctrl.dispose();
  });

  it("auto-resets armed state after timeout without invoking onConfirm", () => {
    const onChange = vi.fn();
    const onConfirm = vi.fn();
    const ctrl = createConfirmDeleteController({
      timeoutMs: DEFAULT_CONFIRM_DELETE_TIMEOUT_MS,
      onChange,
    });

    ctrl.trigger(onConfirm);
    expect(ctrl.isArmed()).toBe(true);

    vi.advanceTimersByTime(DEFAULT_CONFIRM_DELETE_TIMEOUT_MS - 1);
    expect(ctrl.isArmed()).toBe(true);

    vi.advanceTimersByTime(1);
    expect(ctrl.isArmed()).toBe(false);
    expect(onConfirm).not.toHaveBeenCalled();
    expect(onChange).toHaveBeenNthCalledWith(1, true);
    expect(onChange).toHaveBeenNthCalledWith(2, false);
  });

  it("resets cleanly on note/menu state change and cancels pending timeout", () => {
    const onChange = vi.fn();
    const onConfirm = vi.fn();
    const ctrl = createConfirmDeleteController({
      timeoutMs: 2500,
      onChange,
    });

    ctrl.trigger(onConfirm);
    expect(ctrl.isArmed()).toBe(true);

    // Simulate resetKey changing (e.g. switched active note or closed popup)
    ctrl.reset();
    expect(ctrl.isArmed()).toBe(false);
    expect(onChange).toHaveBeenCalledTimes(2);

    // Timer was cleared so advancing time emits no extra state updates
    vi.advanceTimersByTime(5000);
    expect(onChange).toHaveBeenCalledTimes(2);
    expect(onConfirm).not.toHaveBeenCalled();
  });
});

describe("NoteMoreMenuContent", () => {
  beforeEach(() => {
    setLocale("en");
  });

  it("renders all 6 swatches, live color label testid, multi-tab actions, and zero native title=", () => {
    const html = renderToStaticMarkup(
      <NoteMoreMenuContent
        color="graphite"
        theme={NOTE_THEMES.graphite}
        isMultiTab
        collapsed={false}
        newNoteTabShortcut="Ctrl+T"
        cheatSheetShortcut="Ctrl+/"
        colorLabelTestId="note-popup-color-label"
        onSelectColor={() => {}}
        onRename={() => {}}
        onNewTab={() => {}}
        onToggleCollapse={() => {}}
        onDetachTab={() => {}}
        onMergeAll={() => {}}
        onOpenCheatSheet={() => {}}
        onOpenSettings={() => {}}
        onConfirmDelete={() => {}}
      />
    );

    expect(html).toContain('data-testid="note-popup-color-label"');
    expect(html).toContain("Graphite");
    expect(html).toContain('aria-pressed="true"');
    // All 6 swatches rendered as accessible buttons
    expect(
      (html.match(/aria-pressed="/g) ?? []).length
    ).toBe(NOTE_COLORS.length);
    // Multi-tab expanded actions
    expect(html).toContain("Collapse note");
    expect(html).toContain("Move to new window");
    expect(html).toContain("Ctrl+T");
    expect(html).toContain("Ctrl+/");
    expect(html).toContain("Delete note");
    // Hard rule: zero native title=
    expect(html).not.toContain(" title=");
  });

  it("switches collapse label to expand in collapsed multi-tab popup and hides multi-tab items for single tab", () => {
    const collapsedMulti = renderToStaticMarkup(
      <NoteMoreMenuContent
        color="yellow"
        theme={NOTE_THEMES.yellow}
        isMultiTab
        collapsed
        newNoteTabShortcut="Ctrl+T"
        cheatSheetShortcut="Ctrl+/"
        onSelectColor={() => {}}
        onRename={() => {}}
        onNewTab={() => {}}
        onToggleCollapse={() => {}}
        onDetachTab={() => {}}
        onMergeAll={() => {}}
        onOpenCheatSheet={() => {}}
        onOpenSettings={() => {}}
        onConfirmDelete={() => {}}
      />
    );
    expect(collapsedMulti).toContain("Expand note");
    expect(collapsedMulti).toContain("Cream");

    const singleTab = renderToStaticMarkup(
      <NoteMoreMenuContent
        color="mint"
        theme={NOTE_THEMES.mint}
        isMultiTab={false}
        collapsed={false}
        newNoteTabShortcut="Ctrl+T"
        cheatSheetShortcut="Ctrl+/"
        onSelectColor={() => {}}
        onRename={() => {}}
        onNewTab={() => {}}
        onToggleCollapse={() => {}}
        onDetachTab={() => {}}
        onMergeAll={() => {}}
        onOpenCheatSheet={() => {}}
        onOpenSettings={() => {}}
        onConfirmDelete={() => {}}
      />
    );
    expect(singleTab).toContain("Mint");
    expect(singleTab).not.toContain("Move to new window");
    expect(singleTab).not.toContain("Collapse note");
    expect(singleTab).not.toContain(" title=");
  });
});

describe("NoteSyncAlertCard & NoteWelcomeGuideCard", () => {
  beforeEach(() => {
    setLocale("en");
  });

  it("renders NoteSyncAlertCard in light and dark themes with narrow-window wrap, configurable clamp, and zero native title=", () => {
    const lightHtml = renderToStaticMarkup(
      <NoteSyncAlertCard
        alert={SAMPLE_SYNC_ALERT}
        theme={NOTE_THEMES.yellow}
        descriptionClamp={3}
        onPrimaryAction={() => {}}
        onDismiss={() => {}}
      />
    );
    expect(lightHtml).toContain("Sign-in expired");
    expect(lightHtml).toContain("Sign in again");
    expect(lightHtml).toContain("Don&#x27;t remind");
    expect(lightHtml).toContain("line-clamp-3");
    expect(lightHtml).toContain("flex-wrap");
    expect(lightHtml).toContain("whitespace-nowrap");
    expect(lightHtml).toContain('aria-label="Don&#x27;t remind"');
    expect(lightHtml).not.toContain(" title=");

    const darkCompactHtml = renderToStaticMarkup(
      <NoteSyncAlertCard
        alert={SAMPLE_SYNC_ALERT}
        theme={NOTE_THEMES.graphite}
        descriptionClamp={2}
        className="p-2.5"
        onPrimaryAction={() => {}}
        onDismiss={() => {}}
      />
    );
    expect(darkCompactHtml).toContain("line-clamp-2");
    expect(darkCompactHtml).toContain("hover:bg-white/10");
    expect(darkCompactHtml).not.toContain(" title=");
  });

  it("renders NoteWelcomeGuideCard in light and dark themes with narrow-window wrap and zero native title=", () => {
    const lightHtml = renderToStaticMarkup(
      <NoteWelcomeGuideCard
        theme={NOTE_THEMES.yellow}
        onLogin={() => {}}
        onDismiss={() => {}}
      />
    );
    expect(lightHtml).toContain("flex-wrap");
    expect(lightHtml).toContain("whitespace-nowrap");
    expect(lightHtml).toContain("hover:bg-black/8");
    expect(lightHtml).not.toContain(" title=");

    const darkHtml = renderToStaticMarkup(
      <NoteWelcomeGuideCard
        theme={NOTE_THEMES.graphite}
        className="p-2.5"
        onLogin={() => {}}
        onDismiss={() => {}}
      />
    );
    expect(darkHtml).toContain("hover:bg-white/10");
    expect(darkHtml).toContain("p-2.5");
    expect(darkHtml).not.toContain(" title=");
  });
});
