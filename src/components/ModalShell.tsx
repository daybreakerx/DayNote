import {
  type CSSProperties,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
} from "react";

export const MODAL_BACKDROP_CLASS = "bg-[#23201A]/45 backdrop-blur-[2px]";

export const FOCUSABLE_SELECTOR = [
  "a[href]",
  "area[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "iframe",
  "[contenteditable='true']",
  "[tabindex]:not([tabindex='-1'])",
].join(", ");

export interface FocusableElementLike {
  focus: (options?: FocusOptions) => void;
  isConnected?: boolean;
  tagName?: string;
  tabIndex?: number;
  hidden?: boolean;
  hasAttribute?: (name: string) => boolean;
  getAttribute?: (name: string) => string | null;
  closest?: (selector: string) => unknown;
}

export interface ModalPanelLike extends FocusableElementLike {
  querySelectorAll: (selector: string) => Iterable<FocusableElementLike>;
  contains: (other: Node | null) => boolean;
}

export interface ModalDocumentLike {
  activeElement: unknown;
  body?: unknown;
}

export interface ModalWindowLike {
  addEventListener: (
    type: string,
    listener: (event: KeyboardEvent) => void,
    options?: boolean | AddEventListenerOptions
  ) => void;
  removeEventListener: (
    type: string,
    listener: (event: KeyboardEvent) => void,
    options?: boolean | EventListenerOptions
  ) => void;
  getComputedStyle?: (el: Element) => { display?: string; visibility?: string };
}

export interface ModalShellProps {
  open: boolean;
  onClose: () => void;
  positioning?: "fixed" | "absolute";
  zIndexClass?: string;
  overlayClassName?: string;
  panelClassName?: string;
  panelStyle?: CSSProperties;
  ariaLabel?: string;
  ariaLabelledBy?: string;
  ariaDescribedBy?: string;
  closeOnEscape?: boolean;
  closeOnOverlay?: boolean;
  isDismissible?: boolean;
  initialFocusRef?: RefObject<HTMLElement | null>;
  restoreFocusRef?: RefObject<HTMLElement | null>;
  children: ReactNode;
}

function isFocusableHandle(value: unknown): value is FocusableElementLike {
  return (
    Boolean(value) &&
    typeof value === "object" &&
    typeof (value as FocusableElementLike).focus === "function"
  );
}

export function isElementFocusable(
  el: FocusableElementLike,
  win?: ModalWindowLike | null
): boolean {
  if (el.hidden) return false;
  if (el.hasAttribute?.("disabled") || el.hasAttribute?.("hidden")) {
    return false;
  }
  if (el.getAttribute?.("aria-hidden") === "true") return false;
  if (el.getAttribute?.("tabindex") === "-1") return false;
  if (el.closest?.("[inert], [aria-hidden='true']")) return false;

  if (win?.getComputedStyle && typeof Element !== "undefined" && el instanceof Element) {
    const style = win.getComputedStyle(el);
    if (style.display === "none" || style.visibility === "hidden") {
      return false;
    }
  }
  return true;
}

export function getFocusableElements(
  panel: ModalPanelLike,
  win?: ModalWindowLike | null
): FocusableElementLike[] {
  const candidates = Array.from(panel.querySelectorAll(FOCUSABLE_SELECTOR));
  return candidates.filter((el) => isElementFocusable(el, win));
}

export function pickInitialFocusTarget(
  panel: ModalPanelLike,
  initialFocusEl?: FocusableElementLike | null,
  win?: ModalWindowLike | null
): FocusableElementLike {
  if (
    initialFocusEl &&
    initialFocusEl.isConnected !== false &&
    isElementFocusable(initialFocusEl, win)
  ) {
    return initialFocusEl;
  }
  const focusables = getFocusableElements(panel, win);
  // Prefer a non-iframe control first so keyboard Esc stays in the parent document
  // when a modal embeds a third-party iframe (e.g. Alipay QR checkout).
  const firstNonIframe = focusables.find(
    (el) => el.tagName?.toUpperCase() !== "IFRAME"
  );
  return firstNonIframe ?? focusables[0] ?? panel;
}

export function restoreModalFocus(
  restoreEl: FocusableElementLike | null | undefined,
  previouslyFocused: FocusableElementLike | null
): void {
  const target = restoreEl ?? previouslyFocused;
  if (target && target.isConnected !== false) {
    target.focus();
  }
}

export function handleModalFocusTrapKeyDown(
  event: Pick<KeyboardEvent, "key" | "shiftKey" | "preventDefault">,
  panel: ModalPanelLike,
  doc: ModalDocumentLike,
  win?: ModalWindowLike | null
): boolean {
  if (event.key !== "Tab") return false;

  const focusables = getFocusableElements(panel, win);
  if (focusables.length === 0) {
    event.preventDefault();
    panel.focus();
    return true;
  }

  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const active = doc.activeElement;
  const activeInPanel = Boolean(active && panel.contains(active as Node));

  if (!activeInPanel || active === panel) {
    event.preventDefault();
    (event.shiftKey ? last : first).focus();
    return true;
  }

  if (event.shiftKey) {
    if (active === first) {
      event.preventDefault();
      last.focus();
      return true;
    }
    return false;
  }

  if (active === last) {
    event.preventDefault();
    first.focus();
    return true;
  }

  return false;
}

export interface AttachModalShellBehaviorOptions {
  panel: ModalPanelLike;
  doc: ModalDocumentLike;
  win: ModalWindowLike;
  getIsDismissible: () => boolean;
  getCloseOnEscape: () => boolean;
  getInitialFocusEl?: () => FocusableElementLike | null | undefined;
  getRestoreFocusEl?: () => FocusableElementLike | null | undefined;
  onDismiss: () => void;
}

export function attachModalShellBehavior({
  panel,
  doc,
  win,
  getIsDismissible,
  getCloseOnEscape,
  getInitialFocusEl,
  getRestoreFocusEl,
  onDismiss,
}: AttachModalShellBehaviorOptions): () => void {
  const rawActive = doc.activeElement;
  const previouslyFocused =
    isFocusableHandle(rawActive) && rawActive !== doc.body ? rawActive : null;

  const initialTarget = pickInitialFocusTarget(
    panel,
    getInitialFocusEl?.() ?? null,
    win
  );
  initialTarget.focus();

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.isComposing) return;

    if (event.key === "Escape") {
      if (event.repeat) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      if (getCloseOnEscape() && getIsDismissible()) {
        event.preventDefault();
        event.stopPropagation();
        onDismiss();
      } else if (!getIsDismissible()) {
        event.preventDefault();
        event.stopPropagation();
      }
      return;
    }

    if (event.key === "Tab") {
      handleModalFocusTrapKeyDown(event, panel, doc, win);
    }
  };

  win.addEventListener("keydown", onKeyDown, true);

  return () => {
    win.removeEventListener("keydown", onKeyDown, true);
    restoreModalFocus(getRestoreFocusEl?.() ?? null, previouslyFocused);
  };
}

export function createModalDismissGuard(
  getIsDismissible: () => boolean,
  onClose: () => void
): { dismiss: () => boolean; reset: () => void } {
  let dismissed = false;
  return {
    dismiss: () => {
      if (!getIsDismissible() || dismissed) return false;
      dismissed = true;
      onClose();
      return true;
    },
    reset: () => {
      dismissed = false;
    },
  };
}

export function ModalShell({
  open,
  onClose,
  positioning = "fixed",
  zIndexClass = "z-50",
  overlayClassName,
  panelClassName,
  panelStyle,
  ariaLabel,
  ariaLabelledBy,
  ariaDescribedBy,
  closeOnEscape = true,
  closeOnOverlay = true,
  isDismissible = true,
  initialFocusRef,
  restoreFocusRef,
  children,
}: ModalShellProps) {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const isDismissibleRef = useRef(isDismissible);
  isDismissibleRef.current = isDismissible;
  const closeOnEscapeRef = useRef(closeOnEscape);
  closeOnEscapeRef.current = closeOnEscape;
  const initialFocusRefHolder = useRef(initialFocusRef);
  initialFocusRefHolder.current = initialFocusRef;
  const restoreFocusRefHolder = useRef(restoreFocusRef);
  restoreFocusRefHolder.current = restoreFocusRef;
  const dismissGuardRef = useRef<ReturnType<
    typeof createModalDismissGuard
  > | null>(null);
  if (!dismissGuardRef.current) {
    dismissGuardRef.current = createModalDismissGuard(
      () => isDismissibleRef.current,
      () => onCloseRef.current()
    );
  }

  const triggerDismiss = useCallback(() => {
    dismissGuardRef.current?.dismiss();
  }, []);

  useEffect(() => {
    if (!open) {
      dismissGuardRef.current?.reset();
      return;
    }
    dismissGuardRef.current?.reset();
    const panel = panelRef.current;
    if (!panel || typeof window === "undefined" || typeof document === "undefined") {
      return;
    }

    return attachModalShellBehavior({
      panel,
      doc: document,
      win: window,
      getIsDismissible: () => isDismissibleRef.current,
      getCloseOnEscape: () => closeOnEscapeRef.current,
      getInitialFocusEl: () => initialFocusRefHolder.current?.current ?? null,
      getRestoreFocusEl: () => restoreFocusRefHolder.current?.current ?? null,
      onDismiss: triggerDismiss,
    });
  }, [open, triggerDismiss]);

  if (!open) return null;

  const handleOverlayMouseDown = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    if (!closeOnOverlay || !isDismissible) return;
    triggerDismiss();
  };

  const overlayClasses = [
    positioning,
    "inset-0",
    zIndexClass,
    "flex items-center justify-center p-4",
    MODAL_BACKDROP_CLASS,
    overlayClassName,
  ]
    .filter(Boolean)
    .join(" ");

  const panelClasses = ["dn-popover-in outline-none", panelClassName]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={overlayClasses} onMouseDown={handleOverlayMouseDown}>
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        aria-describedby={ariaDescribedBy}
        tabIndex={-1}
        className={panelClasses}
        style={panelStyle}
      >
        {children}
      </div>
    </div>
  );
}
