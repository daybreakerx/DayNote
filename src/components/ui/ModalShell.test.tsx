import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import {
  attachModalShellBehavior,
  createModalDismissGuard,
  type FocusableElementLike,
  handleModalFocusTrapKeyDown,
  MODAL_BACKDROP_CLASS,
  type ModalDocumentLike,
  type ModalPanelLike,
  ModalShell,
  type ModalWindowLike,
  pickInitialFocusTarget,
  restoreModalFocus,
} from "./ModalShell";

interface MockEl extends FocusableElementLike {
  id: string;
  focusCount: number;
  isConnected: boolean;
  tagName: string;
  attrs: Record<string, string>;
}

function createMockElement(
  id: string,
  options: {
    tagName?: string;
    isConnected?: boolean;
    hidden?: boolean;
    attrs?: Record<string, string>;
    onFocus?: (el: MockEl) => void;
  } = {}
): MockEl {
  const attrs = options.attrs ?? {};
  const el: MockEl = {
    id,
    focusCount: 0,
    isConnected: options.isConnected ?? true,
    hidden: options.hidden ?? false,
    tagName: options.tagName ?? "BUTTON",
    attrs,
    hasAttribute: (name) => Object.hasOwn(attrs, name),
    getAttribute: (name) => (name in attrs ? attrs[name] : null),
    closest: () => null,
    focus: () => {
      el.focusCount += 1;
      options.onFocus?.(el);
    },
  };
  return el;
}

function createMockEnv(children: MockEl[], initialActive?: MockEl | null) {
  const doc: ModalDocumentLike = {
    activeElement: initialActive ?? null,
    body: { id: "body" },
  };
  const listeners = new Map<string, Set<(event: KeyboardEvent) => void>>();
  const win: ModalWindowLike = {
    addEventListener: (type, listener) => {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(listener);
    },
    removeEventListener: (type, listener) => {
      listeners.get(type)?.delete(listener);
    },
  };

  for (const child of children) {
    const prevFocus = child.focus;
    child.focus = () => {
      prevFocus();
      doc.activeElement = child;
    };
  }

  const panelBase = createMockElement("panel", {
    tagName: "DIV",
    onFocus: () => {
      doc.activeElement = panel;
    },
  });

  const panel: ModalPanelLike & MockEl = {
    ...panelBase,
    querySelectorAll: () => children,
    contains: (target) =>
      (target as unknown) === panel ||
      children.some((child) => (child as unknown) === target),
  };

  const dispatchKeyDown = (overrides: {
    key: string;
    shiftKey?: boolean;
    repeat?: boolean;
    isComposing?: boolean;
  }) => {
    const event = {
      key: overrides.key,
      shiftKey: overrides.shiftKey ?? false,
      repeat: overrides.repeat ?? false,
      isComposing: overrides.isComposing ?? false,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent;

    for (const listener of listeners.get("keydown") ?? []) {
      listener(event);
    }
    return event;
  };

  return { doc, win, panel, dispatchKeyDown, listeners };
}

describe("ModalShell markup & positioning", () => {
  it("renders nothing when open is false", () => {
    const html = renderToStaticMarkup(
      <ModalShell open={false} onClose={() => {}} ariaLabel="Closed">
        <div>Hidden</div>
      </ModalShell>
    );
    expect(html).toBe("");
  });

  it("renders warm-charcoal backdrop, .dn-popover-in, fixed z-50 default, and dialog ARIA on panel", () => {
    const html = renderToStaticMarkup(
      <ModalShell
        open
        onClose={() => {}}
        ariaLabel="Payment Modal"
        panelClassName="max-w-sm"
      >
        <button type="button">Close</button>
      </ModalShell>
    );

    expect(html).toContain(MODAL_BACKDROP_CLASS);
    expect(html).toContain("fixed inset-0 z-50");
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('aria-label="Payment Modal"');
    expect(html).toContain('tabindex="-1"');
    expect(html).toContain("dn-popover-in");
    expect(html).not.toContain(" title=");
  });

  it("supports positioning='absolute' with zIndexClass='z-40' and labelledby/describedby", () => {
    const html = renderToStaticMarkup(
      <ModalShell
        open
        onClose={() => {}}
        positioning="absolute"
        zIndexClass="z-40"
        ariaLabelledBy="dialog-title"
        ariaDescribedBy="dialog-desc"
      >
        <h2 id="dialog-title">Unsaved Changes</h2>
        <p id="dialog-desc">Save before closing?</p>
      </ModalShell>
    );

    expect(html).toContain("absolute inset-0 z-40");
    expect(html).not.toContain("fixed inset-0");
    expect(html).toContain('aria-labelledby="dialog-title"');
    expect(html).toContain('aria-describedby="dialog-desc"');
  });
});

describe("ModalShell focus trap, Esc dismissal, isDismissible, and focus restoration", () => {
  it("traps Tab and Shift+Tab within focusable modal children including iframes safely", () => {
    const btnClose = createMockElement("btn-close");
    const qrIframe = createMockElement("alipay-iframe", { tagName: "IFRAME" });
    const btnCheck = createMockElement("btn-check");
    const disabledBtn = createMockElement("btn-disabled", {
      attrs: { disabled: "" },
    });

    const { doc, win, panel } = createMockEnv([
      btnClose,
      qrIframe,
      disabledBtn,
      btnCheck,
    ]);

    // Last -> Tab wraps to first
    doc.activeElement = btnCheck;
    const tabFromLast = {
      key: "Tab",
      shiftKey: false,
      preventDefault: vi.fn(),
    };
    expect(handleModalFocusTrapKeyDown(tabFromLast, panel, doc, win)).toBe(true);
    expect(tabFromLast.preventDefault).toHaveBeenCalledTimes(1);
    expect(doc.activeElement).toBe(btnClose);

    // First -> Shift+Tab wraps to last
    const shiftTabFromFirst = {
      key: "Tab",
      shiftKey: true,
      preventDefault: vi.fn(),
    };
    expect(handleModalFocusTrapKeyDown(shiftTabFromFirst, panel, doc, win)).toBe(
      true
    );
    expect(shiftTabFromFirst.preventDefault).toHaveBeenCalledTimes(1);
    expect(doc.activeElement).toBe(btnCheck);

    // Middle element (iframe) -> Tab does not force-wrap prematurely
    doc.activeElement = qrIframe;
    const tabFromIframe = {
      key: "Tab",
      shiftKey: false,
      preventDefault: vi.fn(),
    };
    expect(handleModalFocusTrapKeyDown(tabFromIframe, panel, doc, win)).toBe(
      false
    );
    expect(tabFromIframe.preventDefault).not.toHaveBeenCalled();

    // Focus escaped outside panel -> Tab restores to first, Shift+Tab to last
    doc.activeElement = createMockElement("outside-el");
    const tabFromOutside = {
      key: "Tab",
      shiftKey: false,
      preventDefault: vi.fn(),
    };
    expect(handleModalFocusTrapKeyDown(tabFromOutside, panel, doc, win)).toBe(
      true
    );
    expect(doc.activeElement).toBe(btnClose);
  });

  it("falls back to panel focus when there are no focusable children", () => {
    const { doc, win, panel } = createMockEnv([]);
    expect(pickInitialFocusTarget(panel, null, win)).toBe(panel);

    const tabEvent = {
      key: "Tab",
      shiftKey: false,
      preventDefault: vi.fn(),
    };
    expect(handleModalFocusTrapKeyDown(tabEvent, panel, doc, win)).toBe(true);
    expect(tabEvent.preventDefault).toHaveBeenCalledTimes(1);
    expect(doc.activeElement).toBe(panel);
  });

  it("prefers first non-iframe control for initial focus so Esc stays in parent window", () => {
    const iframe = createMockElement("qr-iframe", { tagName: "IFRAME" });
    const closeBtn = createMockElement("close-btn", { tagName: "BUTTON" });
    const { win, panel } = createMockEnv([iframe, closeBtn]);

    expect(pickInitialFocusTarget(panel, null, win)).toBe(closeBtn);
  });

  it("closes at most once on Escape and restores focus to previously focused element on unmount", () => {
    const triggerBtn = createMockElement("trigger-btn");
    const cancelBtn = createMockElement("cancel-btn");
    const confirmBtn = createMockElement("confirm-btn");
    const { doc, win, panel, dispatchKeyDown } = createMockEnv(
      [cancelBtn, confirmBtn],
      triggerBtn
    );

    const onClose = vi.fn();
    const guard = createModalDismissGuard(() => true, onClose);

    const cleanup = attachModalShellBehavior({
      panel,
      doc,
      win,
      getIsDismissible: () => true,
      getCloseOnEscape: () => true,
      getInitialFocusEl: () => confirmBtn,
      onDismiss: () => {
        guard.dismiss();
      },
    });

    // Initial focus moved to initialFocusEl
    expect(doc.activeElement).toBe(confirmBtn);

    // Repeated Esc keydown does not dismiss
    dispatchKeyDown({ key: "Escape", repeat: true });
    expect(onClose).not.toHaveBeenCalled();

    // First real Esc calls onClose once; second Esc during close cycle does not duplicate
    const esc1 = dispatchKeyDown({ key: "Escape" });
    const esc2 = dispatchKeyDown({ key: "Escape" });
    expect(esc1.preventDefault).toHaveBeenCalledTimes(1);
    expect(esc2.preventDefault).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Unmount restores focus to previously focused trigger button
    cleanup();
    expect(triggerBtn.focusCount).toBe(1);
  });

  it("blocks Escape and overlay dismissal when isDismissible is false, then allows once re-enabled", () => {
    const cancelBtn = createMockElement("cancel-btn");
    const { doc, win, panel, dispatchKeyDown } = createMockEnv([cancelBtn]);

    let dismissible = false;
    const onClose = vi.fn();
    const guard = createModalDismissGuard(() => dismissible, onClose);

    const cleanup = attachModalShellBehavior({
      panel,
      doc,
      win,
      getIsDismissible: () => dismissible,
      getCloseOnEscape: () => true,
      onDismiss: () => {
        guard.dismiss();
      },
    });

    // Blocked while isDismissible === false (both Esc and overlay guard)
    const blockedEsc = dispatchKeyDown({ key: "Escape" });
    expect(blockedEsc.preventDefault).toHaveBeenCalledTimes(1);
    expect(guard.dismiss()).toBe(false);
    expect(onClose).not.toHaveBeenCalled();

    // Re-enabled once saving finishes -> Esc closes cleanly once
    dismissible = true;
    dispatchKeyDown({ key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);

    // Overlay guard cannot fire a second time in the same open cycle
    expect(guard.dismiss()).toBe(false);
    expect(onClose).toHaveBeenCalledTimes(1);

    cleanup();
  });

  it("prefers restoreFocusRef over previouslyFocused and skips disconnected targets", () => {
    const prev = createMockElement("prev");
    const explicitRestore = createMockElement("explicit");
    restoreModalFocus(explicitRestore, prev);
    expect(explicitRestore.focusCount).toBe(1);
    expect(prev.focusCount).toBe(0);

    const disconnected = createMockElement("gone", { isConnected: false });
    restoreModalFocus(null, disconnected);
    expect(disconnected.focusCount).toBe(0);
  });
});
