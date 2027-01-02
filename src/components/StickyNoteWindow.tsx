import {
  AlertCircle,
  BookOpen,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  Lock,
  LockOpen,
  Merge,
  MoreHorizontal,
  PanelLeftClose,
  PanelRightClose,
  PanelTopClose,
  Pencil,
  Pin,
  Plus,
  Settings,
  Sparkles,
  SquarePlus,
  Trash2,
  X,
} from "lucide-react";
import {
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  cheatsheetBridge,
  isTauriRuntime,
  noteBridge,
  notePopupBridge,
  settingsBridge,
  syncBridge,
  trayBridge,
} from "../lib/bridge";
import type { NotePopupAction, NotePopupKind } from "../lib/bridge/notePopupBridge";
import {
  evaluateStickySyncAlert,
  formatNormalSyncTooltip,
  shouldShowWelcomeCloudGuide,
} from "../lib/syncAlert";
import type { SyncSnapshot } from "../types/sync";
import {
  buildLocalConflictCopyTitle,
  shouldCreateRemotePullConflictCopy,
} from "../lib/syncHelpers";
import { NoteContentSaver } from "../lib/noteContentSaver";
import { useEditorFontZoom } from "../lib/fontZoom";
import { isWin10CssFrame } from "../lib/windowFrame";
import {
  ImageTooLargeError,
  preparePastedImage,
  SvgImageUnsupportedError,
} from "../lib/imagePaste";
import { clearBlobUrlCache } from "../lib/resolveImageSrc";
import {
  NOTE_COLORS,
  NOTE_THEMES,
  type DockEdge,
  type DockHideMode,
  type DockStatePayload,
  type DockVisualState,
  type MergePreviewPayload,
  type Note,
  type NoteColor,
  type TabSummary,
  type WindowTabsPayload,
} from "../types/note";
import {
  clampNoteFontSize,
  DEFAULT_DOCK_HANDLE_LENGTH,
  DEFAULT_DOCK_HIDE_MODE,
  DEFAULT_DOCK_PEEK_WIDTH,
  DEFAULT_NOTE_FONT_SIZE,
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  MAX_NOTE_FONT_SIZE,
  MIN_NOTE_FONT_SIZE,
  type NewNoteMode,
  type ShortcutConfig,
} from "../types/settings";
import { MarkdownEditor, type MarkdownEditorHandle } from "./MarkdownEditor";
import { Tooltip } from "./Tooltip";
import { getNoteColorLabel, t as tGlobal, useI18n } from "../lib/i18n";
import {
  OVERFLOW_POPOVER_WIDTH_PX,
  computeCollapsedOverflowLayout,
  computeOverflowBridge,
  computeOverflowPopoverLeft,
  computeTopTabLayout,
  computeVisibleSlotsForNewTab,
} from "../lib/tabLayout";
import {
  HOVER_INTENT_CONSTANTS,
  buildSafeTriangle,
  createHoverIntentController,
  evaluateSafeTriangleMove,
  resolveOverflowClickAction,
  type OverflowOpenMode,
} from "../lib/hoverIntent";

interface DockHandleMetrics {
  offset?: number;
  length: number;
  thickness: number;
}

interface TabDragState {
  draggedId: string;
  started: boolean;
  detachReady: boolean;
  dropTargetId: string | null;
  dropSide: "before" | "after" | null;
}

interface StickyNoteWindowProps {
  windowLabel?: string;
  initialGroupId?: string | null;
  initialNote: Note;
  initialTabs?: TabSummary[];
  initialPinned?: boolean;
  initialCollapsed?: boolean;
  initialDockState?: DockStatePayload;
  autoFocusTitle?: boolean;
  initialShortcuts?: ShortcutConfig;
  initialDockHideMode?: DockHideMode;
  initialDockStripWidth?: number;
  initialDockPeekWidth?: number;
  initialDockHandleLength?: number;
  initialNoteFontSize?: number;
}

const DOCK_EDGE_LABEL_KEY = {
  left: "dock.edge.left",
  right: "dock.edge.right",
  top: "dock.edge.top",
} as const;

const TAB_DRAG_THRESHOLD_PX = 6;
const TAB_DETACH_OUTSIDE_MARGIN_PX = 24;

function getErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function fireAndForget(result: Promise<unknown> | void): void {
  void Promise.resolve(result).catch(() => {});
}

function toDefaultTabs(note: Note): TabSummary[] {
  return [
    {
      id: note.meta.id,
      title: note.meta.title,
      color: note.meta.color,
    },
  ];
}

export function StickyNoteWindow({
  windowLabel,
  initialGroupId = null,
  initialNote,
  initialTabs,
  initialPinned,
  initialCollapsed,
  initialDockState,
  autoFocusTitle = false,
  initialShortcuts,
  initialDockHideMode,
  initialDockPeekWidth,
  initialDockHandleLength,
  initialNoteFontSize,
}: StickyNoteWindowProps) {
  const { t, locale } = useI18n();
  const win10Frame = isWin10CssFrame();
  const effectiveWindowLabel = windowLabel || `note-${initialNote.meta.id}`;
  const initialDockEdge: DockEdge | null =
    initialDockState !== undefined
      ? initialDockState.dockEdge
      : initialNote.meta.dockEdge ?? null;

  const [note, setNote] = useState<Note>(initialNote);
  const [groupId, setGroupId] = useState<string | null>(initialGroupId);
  const [tabs, setTabs] = useState<TabSummary[]>(() =>
    initialTabs && initialTabs.length > 0
      ? initialTabs
      : toDefaultTabs(initialNote)
  );
  const [pinned, setPinned] = useState<boolean>(
    initialPinned ?? initialNote.meta.pinned
  );
  const [collapsed, setCollapsed] = useState<boolean>(
    initialCollapsed ?? initialNote.meta.collapsed
  );
  const [dockEdge, setDockEdge] = useState<DockEdge | null>(initialDockEdge);
  const [dockVisualState, setDockVisualState] = useState<DockVisualState>(
    initialDockState?.visualState ?? (initialDockEdge ? "expanded" : "normal")
  );
  const [autoHidePaused, setAutoHidePaused] = useState(
    initialDockState?.autoHidePaused ?? false
  );
  const [shortcuts, setShortcuts] = useState<ShortcutConfig>(
    initialShortcuts ?? DEFAULT_SHORTCUTS
  );
  const [newNoteMode, setNewNoteMode] = useState<NewNoteMode>("window");
  const [dockHideMode, setDockHideMode] = useState<DockHideMode>(
    initialDockState?.dockHideMode ??
      initialDockHideMode ??
      DEFAULT_DOCK_HIDE_MODE
  );
  const [dockPeekWidth, setDockPeekWidth] = useState<number>(
    initialDockPeekWidth ?? DEFAULT_DOCK_PEEK_WIDTH
  );
  const [dockHandleLength, setDockHandleLength] = useState<number>(
    initialDockHandleLength ?? DEFAULT_DOCK_HANDLE_LENGTH
  );
  const [noteFontSize, setNoteFontSize] = useState<number>(() =>
    typeof initialNoteFontSize === "number"
      ? clampNoteFontSize(initialNoteFontSize)
      : DEFAULT_NOTE_FONT_SIZE
  );
  const [dockHandleMetrics, setDockHandleMetrics] =
    useState<DockHandleMetrics | null>(() => {
      if (initialDockState?.visualState !== "hidden") return null;
      return {
        offset: initialDockState.handleOffset,
        length:
          initialDockState.handleLength ??
          initialDockHandleLength ??
          DEFAULT_DOCK_HANDLE_LENGTH,
        thickness:
          initialDockState.handleThickness ??
          initialDockPeekWidth ??
          DEFAULT_DOCK_PEEK_WIDTH,
      };
    });
  const [menuOpen, setMenuOpen] = useState(false);
  const [syncSnapshot, setSyncSnapshot] = useState<SyncSnapshot | null>(null);
  const [syncAlertOpen, setSyncAlertOpen] = useState(false);
  const [syncAlertPopoverLeft, setSyncAlertPopoverLeft] = useState(8);
  const [welcomeCloudGuideDismissed, setWelcomeCloudGuideDismissed] =
    useState(true);
  const [welcomeGuideOpen, setWelcomeGuideOpen] = useState(false);
  const [welcomeGuidePopoverLeft, setWelcomeGuidePopoverLeft] = useState(8);
  const [collapsedPopupKind, setCollapsedPopupKind] =
    useState<NotePopupKind | null>(null);
  const [overflowMode, setOverflowMode] = useState<OverflowOpenMode>("closed");
  const overflowOpen = overflowMode !== "closed";
  const [headerContentWidth, setHeaderContentWidth] = useState<number>(() =>
    Math.max(220, initialNote.meta.width - 14)
  );
  const [overflowPos, setOverflowPos] = useState<{
    left: number;
    maxWidth?: number;
    bridgeLeft: number;
    bridgeWidth: number;
  } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [editingTitle, setEditingTitle] = useState(Boolean(autoFocusTitle));
  const [titleDraft, setTitleDraft] = useState(initialNote.meta.title);
  const [titleError, setTitleError] = useState<string | null>(null);
  const [unsavedErrorsByNote, setUnsavedErrorsByNote] = useState<Record<string, string>>({});
  const [noteTitles, setNoteTitles] = useState<string[]>([
    initialNote.meta.title,
  ]);
  const [mergePreview, setMergePreview] = useState<MergePreviewPayload | null>(
    null
  );
  const [tabDrag, setTabDrag] = useState<TabDragState | null>(null);

  const windowRootRef = useRef<HTMLDivElement | null>(null);
  const headerRef = useRef<HTMLElement | null>(null);
  const confirmTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const titleErrorTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const mountedRef = useRef(true);
  const noticeRef = useRef<(message: string) => void>(() => {});
  const saveErrorStateRef = useRef<(noteId: string, message: string | null) => void>(
    () => {}
  );
  const contentSaverRef = useRef<NoteContentSaver | null>(null);
  if (!contentSaverRef.current) {
    contentSaverRef.current = new NoteContentSaver({
      writeContent: (noteId, content, saveSeq) =>
        noteBridge.patchNote(noteId, { content }, saveSeq),
      setEditingDirty: (noteId, dirty) =>
        syncBridge.setNoteEditingDirty(noteId, dirty),
      flushCloudSync: () => {
        void syncBridge.flushSyncNow().catch(() => {});
      },
      onSaveError: (noteId, error) => {
        const msg = tGlobal("note.localSaveFailed", {
          error: getErrorMessage(error),
        });
        saveErrorStateRef.current(noteId, msg);
        noticeRef.current(msg);
      },
      onSaveSuccess: (noteId) => {
        saveErrorStateRef.current(noteId, null);
      },
    });
  }
  const contentSaver = contentSaverRef.current;
  const urgentFlushAfterSaveRef = useRef(false);
  const deletingRef = useRef(false);
  const lastActivitySentRef = useRef(0);
  const menuPopoverRef = useRef<HTMLDivElement | null>(null);
  const moreButtonRef = useRef<HTMLButtonElement | null>(null);
  const syncAlertDotRef = useRef<HTMLButtonElement | null>(null);
  const syncAlertPopoverRef = useRef<HTMLDivElement | null>(null);
  const syncAlertOpenTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const syncAlertCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const syncAlertPopupHoveredRef = useRef(false);
  const welcomeGuideDotRef = useRef<HTMLButtonElement | null>(null);
  const welcomeGuidePopoverRef = useRef<HTMLDivElement | null>(null);
  const welcomeGuideOpenTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const welcomeGuideCloseTimerRef = useRef<ReturnType<
    typeof setTimeout
  > | null>(null);
  const welcomeGuidePopupHoveredRef = useRef(false);
  const collapsedPopupKindRef = useRef<NotePopupKind | null>(null);
  collapsedPopupKindRef.current = collapsedPopupKind;
  // Captures an already-open focused popup kind on pointerdown so its blur-close
  // before click does not make the subsequent click handler reopen it.
  const suppressPopupReopenKindRef = useRef<NotePopupKind | null>(null);
  const popupActionHandlersRef = useRef<(action: NotePopupAction) => void>(
    () => {}
  );
  const overflowPopoverRef = useRef<HTMLDivElement | null>(null);
  const overflowButtonRef = useRef<HTMLButtonElement | null>(null);
  const actionsRef = useRef<HTMLDivElement | null>(null);
  const titleSpanRefs = useRef<Map<string, HTMLSpanElement>>(new Map());
  const overflowModeRef = useRef<OverflowOpenMode>("closed");
  overflowModeRef.current = overflowMode;
  const overflowOpenedAtRef = useRef(0);
  const overflowCooldownUntilRef = useRef(0);
  const overflowCloseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null
  );
  const collapsedOverflowModeRef = useRef<OverflowOpenMode>("closed");
  const collapsedOverflowOpenedAtRef = useRef(0);
  const collapsedOverflowHoveredRef = useRef(false);
  const collapsedOverflowCloseTimerRef = useRef<ReturnType<
    typeof setTimeout
  > | null>(null);
  const showCollapsedOverflowPopupRef = useRef<(focus: boolean) => void>(
    () => {}
  );
  const overflowTriangleCleanupRef = useRef<(() => void) | null>(null);
  const hoverIntentRef = useRef<ReturnType<
    typeof createHoverIntentController
  > | null>(null);
  const lastTypingAtRef = useRef(0);
  const visibleCountRef = useRef(1);
  const headerContentWidthRef = useRef(headerContentWidth);
  headerContentWidthRef.current = headerContentWidth;
  const dockEdgeRef = useRef(dockEdge);
  dockEdgeRef.current = dockEdge;
  const dockVisualStateRef = useRef(dockVisualState);
  dockVisualStateRef.current = dockVisualState;
  const menuOpenRef = useRef(menuOpen);
  menuOpenRef.current = menuOpen;
  const tabDragRef = useRef(tabDrag);
  tabDragRef.current = tabDrag;
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const titleEditingRef = useRef(Boolean(autoFocusTitle));
  const titleDragCleanupRef = useRef<(() => void) | null>(null);
  const tabDragCleanupRef = useRef<(() => void) | null>(null);
  const expandedHeightRef = useRef<number>(
    Math.max(initialNote.meta.height, 260)
  );
  const hasInitialDockStateRef = useRef(Boolean(initialDockState));
  const editorRef = useRef<MarkdownEditorHandle | null>(null);

  const currentNoteIdRef = useRef(note.meta.id);
  currentNoteIdRef.current = note.meta.id;
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const collapsedRef = useRef(collapsed);
  collapsedRef.current = collapsed;
  const noteWidthRef = useRef(note.meta.width);
  noteWidthRef.current = note.meta.width;
  const dockPeekWidthRef = useRef(dockPeekWidth);
  dockPeekWidthRef.current = dockPeekWidth;
  const dockHandleLengthRef = useRef(dockHandleLength);
  dockHandleLengthRef.current = dockHandleLength;

  const isMultiTab = tabs.length >= 2;
  const topTabLayout = useMemo(
    () =>
      computeTopTabLayout({
        tabs,
        activeTabId: note.meta.id,
        headerContentWidth,
        docked: dockEdge !== null,
        editingTitle,
      }),
    [tabs, note.meta.id, headerContentWidth, dockEdge, editingTitle]
  );
  const topTabs = topTabLayout.visible;
  const overflowTabs = topTabLayout.overflow;
  visibleCountRef.current = topTabLayout.visibleCount;

  const theme = NOTE_THEMES[note.meta.color] ?? NOTE_THEMES.yellow;
  const btnHoverClass = theme.isDark
    ? "hover:bg-white/15"
    : "hover:bg-black/10";
  const activeBtnBg = theme.isDark
    ? "rgba(255, 255, 255, 0.18)"
    : "rgba(0, 0, 0, 0.13)";

  // Sync document background with active tab theme so window resize never flashes a previous tab color,
  // while keeping Win10 CSS rounded frames genuinely transparent at the outer corners.
  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.style.backgroundColor = win10Frame
        ? "transparent"
        : theme.bg;
    }
  }, [theme.bg, win10Frame]);

  // Track the header's actual content width to dynamically decide how many tabs fit.
  useEffect(() => {
    const el = headerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (typeof width === "number" && Number.isFinite(width) && width > 0) {
        setHeaderContentWidth(width);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const resetDeleteConfirm = useCallback(() => {
    setConfirmDelete(false);
    if (confirmTimerRef.current) {
      clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = null;
    }
  }, []);

  const clearOverflowCloseTimer = useCallback(() => {
    if (overflowCloseTimerRef.current) {
      clearTimeout(overflowCloseTimerRef.current);
      overflowCloseTimerRef.current = null;
    }
  }, []);

  const clearOverflowTriangle = useCallback(() => {
    overflowTriangleCleanupRef.current?.();
    overflowTriangleCleanupRef.current = null;
  }, []);

  const clearCloseTimers = useCallback(() => {
    clearOverflowCloseTimer();
    clearOverflowTriangle();
  }, [clearOverflowCloseTimer, clearOverflowTriangle]);

  const openOverflow = useCallback(
    (mode: "hover" | "pinned") => {
      clearCloseTimers();
      hoverIntentRef.current?.cancel();
      overflowOpenedAtRef.current = Date.now();
      overflowModeRef.current = mode;
      setOverflowMode(mode);
    },
    [clearCloseTimers]
  );

  const closeOverflow = useCallback(
    (withCooldown = false) => {
      clearCloseTimers();
      hoverIntentRef.current?.cancel();
      if (withCooldown) {
        overflowCooldownUntilRef.current =
          Date.now() + HOVER_INTENT_CONSTANTS.COOLDOWN_MS;
      }
      overflowModeRef.current = "closed";
      setOverflowMode("closed");
    },
    [clearCloseTimers]
  );

  const scheduleOverflowClose = useCallback(
    (delayMs: number) => {
      clearOverflowCloseTimer();
      overflowCloseTimerRef.current = setTimeout(() => {
        overflowCloseTimerRef.current = null;
        if (overflowModeRef.current === "hover") closeOverflow(false);
      }, delayMs);
    },
    [clearOverflowCloseTimer, closeOverflow]
  );

  const clearCollapsedOverflowCloseTimer = useCallback(() => {
    if (collapsedOverflowCloseTimerRef.current) {
      clearTimeout(collapsedOverflowCloseTimerRef.current);
      collapsedOverflowCloseTimerRef.current = null;
    }
  }, []);

  const updateCollapsedPopupKind = useCallback(
    (next: NotePopupKind | null) => {
      collapsedPopupKindRef.current = next;
      setCollapsedPopupKind(next);
    },
    []
  );

  const hideCollapsedOverflowPopup = useCallback(
    (withCooldown = false) => {
      clearCollapsedOverflowCloseTimer();
      hoverIntentRef.current?.cancel();
      if (withCooldown) {
        overflowCooldownUntilRef.current =
          Date.now() + HOVER_INTENT_CONSTANTS.COOLDOWN_MS;
      }
      collapsedOverflowModeRef.current = "closed";
      collapsedOverflowHoveredRef.current = false;
      if (collapsedPopupKindRef.current === "overflow-tabs") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    },
    [clearCollapsedOverflowCloseTimer, updateCollapsedPopupKind]
  );

  const scheduleCollapsedOverflowClose = useCallback(
    (delayMs = 200) => {
      clearCollapsedOverflowCloseTimer();
      collapsedOverflowCloseTimerRef.current = setTimeout(() => {
        collapsedOverflowCloseTimerRef.current = null;
        if (
          collapsedOverflowModeRef.current === "hover" &&
          !collapsedOverflowHoveredRef.current
        ) {
          hideCollapsedOverflowPopup(false);
        }
      }, delayMs);
    },
    [clearCollapsedOverflowCloseTimer, hideCollapsedOverflowPopup]
  );

  const showCollapsedOverflowPopup = useCallback(
    (focus: boolean) => {
      const btnEl = overflowButtonRef.current;
      if (!btnEl || overflowTabs.length === 0) return;
      clearCollapsedOverflowCloseTimer();
      if (syncAlertOpenTimerRef.current) {
        clearTimeout(syncAlertOpenTimerRef.current);
        syncAlertOpenTimerRef.current = null;
      }
      if (syncAlertCloseTimerRef.current) {
        clearTimeout(syncAlertCloseTimerRef.current);
        syncAlertCloseTimerRef.current = null;
      }
      syncAlertPopupHoveredRef.current = false;
      const rect = btnEl.getBoundingClientRect();
      const estHeight = Math.min(296, 86 + overflowTabs.length * 30);
      collapsedOverflowModeRef.current = focus ? "pinned" : "hover";
      collapsedOverflowOpenedAtRef.current = Date.now();
      updateCollapsedPopupKind("overflow-tabs");
      fireAndForget(
        notePopupBridge.show({
          kind: "overflow-tabs",
          anchorX: rect.left,
          anchorY: rect.top,
          anchorWidth: rect.width,
          anchorHeight: rect.height,
          align: "start",
          width: 216,
          height: estHeight,
          focus,
          payload: {
            color: note.meta.color,
            tabs: overflowTabs.map(({ tab, slotNumber }) => ({
              tab,
              slotNumber,
            })),
            newNoteTabShortcut:
              formatShortcutLabel("CmdOrCtrl+T") || "Ctrl+T",
          },
        })
      );
    },
    [
      clearCollapsedOverflowCloseTimer,
      note.meta.color,
      overflowTabs,
      updateCollapsedPopupKind,
    ]
  );
  showCollapsedOverflowPopupRef.current = showCollapsedOverflowPopup;

  const isOverflowHoverMuted = useCallback((buttons: number) => {
    if (dockVisualStateRef.current === "hidden") return true;
    if (
      titleEditingRef.current ||
      menuOpenRef.current ||
      collapsedPopupKindRef.current === "more-menu" ||
      Boolean(tabDragRef.current?.started)
    ) {
      return true;
    }
    if (buttons !== 0) return true;
    const now = Date.now();
    if (now - lastTypingAtRef.current < HOVER_INTENT_CONSTANTS.TYPING_QUIET_MS) {
      return true;
    }
    if (now < overflowCooldownUntilRef.current) return true;
    return false;
  }, []);

  const getHoverIntent = useCallback(() => {
    if (!hoverIntentRef.current) {
      hoverIntentRef.current = createHoverIntentController({
        onTrigger: () => {
          if (isOverflowHoverMuted(0)) return;
          if (collapsedRef.current && isTauriRuntime()) {
            if (collapsedOverflowModeRef.current !== "closed") return;
            showCollapsedOverflowPopupRef.current(false);
            return;
          }
          if (overflowModeRef.current !== "closed") return;
          openOverflow("hover");
        },
      });
    }
    return hoverIntentRef.current;
  }, [isOverflowHoverMuted, openOverflow]);

  const handleOverflowPointerEnter = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      if (collapsedRef.current && isTauriRuntime()) {
        clearCollapsedOverflowCloseTimer();
        if (collapsedOverflowModeRef.current !== "closed") return;
        if (isOverflowHoverMuted(event.buttons)) return;
        getHoverIntent().enter(event.clientX, event.clientY);
        return;
      }
      // Always cancel any pending close/triangle first (e.g. cursor bouncing back from popover).
      clearCloseTimers();
      if (overflowModeRef.current !== "closed") return;
      if (isOverflowHoverMuted(event.buttons)) return;
      getHoverIntent().enter(event.clientX, event.clientY);
    },
    [
      clearCloseTimers,
      clearCollapsedOverflowCloseTimer,
      getHoverIntent,
      isOverflowHoverMuted,
    ]
  );

  const handleOverflowPointerMove = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      if (collapsedRef.current && isTauriRuntime()) {
        if (collapsedOverflowModeRef.current !== "closed") return;
        hoverIntentRef.current?.move(event.clientX, event.clientY);
        return;
      }
      if (overflowModeRef.current !== "closed") return;
      hoverIntentRef.current?.move(event.clientX, event.clientY);
    },
    []
  );

  const handleOverflowPointerLeave = useCallback(
    (event: ReactPointerEvent<HTMLButtonElement>) => {
      hoverIntentRef.current?.leave();
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          collapsedOverflowModeRef.current === "hover" &&
          !collapsedOverflowHoveredRef.current
        ) {
          scheduleCollapsedOverflowClose(200);
        }
        return;
      }
      if (overflowModeRef.current !== "hover") return;
      const popoverEl = overflowPopoverRef.current;
      if (!popoverEl) {
        scheduleOverflowClose(HOVER_INTENT_CONSTANTS.LEAVE_FALLBACK_MS);
        return;
      }
      const related = event.relatedTarget as Node | null;
      if (related && popoverEl.contains(related)) return;

      clearOverflowCloseTimer();
      clearOverflowTriangle();

      const rect = popoverEl.getBoundingClientRect();
      const triangle = buildSafeTriangle(
        { x: event.clientX, y: event.clientY },
        rect
      );
      const leaveAt = Date.now();
      let maxReachedY = event.clientY;

      const finishCleanup = () => {
        window.removeEventListener("pointermove", onWindowMove);
        document.documentElement.removeEventListener("pointerleave", onDocLeave);
        if (overflowTriangleCleanupRef.current === finishCleanup) {
          overflowTriangleCleanupRef.current = null;
        }
      };

      const onWindowMove = (moveEvent: PointerEvent) => {
        if (overflowModeRef.current !== "hover") {
          finishCleanup();
          return;
        }
        const popover = overflowPopoverRef.current;
        const button = overflowButtonRef.current;
        const target = moveEvent.target instanceof Node ? moveEvent.target : null;
        if (
          (popover && target && popover.contains(target)) ||
          (button && target && button.contains(target))
        ) {
          clearOverflowCloseTimer();
          finishCleanup();
          return;
        }
        const result = evaluateSafeTriangleMove(
          { x: moveEvent.clientX, y: moveEvent.clientY },
          triangle,
          { maxReachedY, leaveAt },
          Date.now()
        );
        if (result.zone === "advancing") {
          maxReachedY = result.nextMaxReachedY;
          scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_HOLD_MS);
        } else if (result.zone === "holding") {
          // Stay inside the triangle without resetting the close timer so high-frequency
          // diagonal pointer moves are not falsely rejected while jitter cannot stall closing.
        } else {
          finishCleanup();
          scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_LEAVE_GRACE_MS);
        }
      };

      const onDocLeave = () => {
        finishCleanup();
        scheduleOverflowClose(HOVER_INTENT_CONSTANTS.TRIANGLE_LEAVE_GRACE_MS);
      };

      overflowTriangleCleanupRef.current = finishCleanup;
      window.addEventListener("pointermove", onWindowMove);
      document.documentElement.addEventListener("pointerleave", onDocLeave);
      scheduleOverflowClose(HOVER_INTENT_CONSTANTS.LEAVE_FALLBACK_MS);
    },
    [
      clearOverflowCloseTimer,
      clearOverflowTriangle,
      scheduleCollapsedOverflowClose,
      scheduleOverflowClose,
    ]
  );

  const handleOverflowPopoverEnter = useCallback(() => {
    clearCloseTimers();
  }, [clearCloseTimers]);

  const handleOverflowPopoverLeave = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (overflowModeRef.current !== "hover") return;
      const related = event.relatedTarget as Node | null;
      if (related && overflowButtonRef.current?.contains(related)) return;
      scheduleOverflowClose(HOVER_INTENT_CONSTANTS.POPOVER_LEAVE_MS);
    },
    [scheduleOverflowClose]
  );

  const handleOverflowButtonClick = useCallback(() => {
    const suppressed = suppressPopupReopenKindRef.current;
    suppressPopupReopenKindRef.current = null;
    setMenuOpen(false);
    setSyncAlertOpen(false);
    resetDeleteConfirm();
    hoverIntentRef.current?.cancel();
    if (collapsedRef.current && isTauriRuntime()) {
      if (suppressed === "overflow-tabs") {
        hideCollapsedOverflowPopup(true);
        return;
      }
      const action = resolveOverflowClickAction(
        collapsedOverflowModeRef.current,
        collapsedOverflowOpenedAtRef.current,
        Date.now()
      );
      if (action === "close") {
        hideCollapsedOverflowPopup(true);
      } else {
        showCollapsedOverflowPopup(true);
      }
      return;
    }
    const action = resolveOverflowClickAction(
      overflowModeRef.current,
      overflowOpenedAtRef.current,
      Date.now()
    );
    if (action === "close") {
      closeOverflow(true);
    } else {
      openOverflow("pinned");
    }
  }, [
    closeOverflow,
    hideCollapsedOverflowPopup,
    openOverflow,
    resetDeleteConfirm,
    showCollapsedOverflowPopup,
  ]);

  // Never leave the overflow state "open" when there is nothing to overflow or the docked window hides.
  useEffect(() => {
    if (overflowTabs.length === 0 || dockVisualState === "hidden") {
      if (overflowModeRef.current !== "closed") {
        closeOverflow(false);
      }
      if (
        collapsedOverflowModeRef.current !== "closed" ||
        collapsedPopupKindRef.current === "overflow-tabs"
      ) {
        hideCollapsedOverflowPopup(false);
      }
    }
  }, [
    overflowTabs.length,
    dockVisualState,
    closeOverflow,
    hideCollapsedOverflowPopup,
  ]);

  // Position the overflow popover relative to the `+N` button, keeping it in sync on resize/tab changes.
  useLayoutEffect(() => {
    if (!overflowOpen || overflowTabs.length === 0) {
      setOverflowPos(null);
      return;
    }
    const update = () => {
      const headerEl = headerRef.current;
      const btnEl = overflowButtonRef.current;
      if (!headerEl || !btnEl) return;
      const headerRect = headerEl.getBoundingClientRect();
      const btnRect = btnEl.getBoundingClientRect();
      if (headerRect.width <= 0 || btnRect.width <= 0) return;
      const anchorLeft = btnRect.left - headerRect.left;
      if (collapsedRef.current) {
        const actionsEl = actionsRef.current;
        const actionsWidth = actionsEl
          ? Math.max(0, headerRect.right - actionsEl.getBoundingClientRect().left)
          : 54;
        const layout = computeCollapsedOverflowLayout(
          anchorLeft,
          btnRect.width,
          headerRect.width,
          actionsWidth
        );
        setOverflowPos({
          left: layout.left,
          maxWidth: layout.maxWidth,
          bridgeLeft: 0,
          bridgeWidth: 0,
        });
      } else {
        const popoverWidth = Math.min(
          OVERFLOW_POPOVER_WIDTH_PX,
          Math.max(120, headerRect.width - 16)
        );
        const left = computeOverflowPopoverLeft(
          anchorLeft,
          headerRect.width,
          popoverWidth
        );
        const bridge = computeOverflowBridge(
          anchorLeft,
          btnRect.width,
          left,
          popoverWidth
        );
        setOverflowPos({
          left,
          bridgeLeft: bridge.bridgeLeft,
          bridgeWidth: bridge.bridgeWidth,
        });
      }
    };
    update();
    if (typeof window === "undefined") return;
    const raf = window.requestAnimationFrame(update);
    return () => window.cancelAnimationFrame(raf);
  }, [overflowOpen, overflowTabs.length, headerContentWidth, collapsed, topTabLayout]);

  // Cleanup overflow timers, safe-triangle listeners, hover sampler and blob URLs on unmount.
  useEffect(() => {
    return () => {
      clearOverflowCloseTimer();
      clearOverflowTriangle();
      clearCollapsedOverflowCloseTimer();
      hoverIntentRef.current?.cancel();
      hoverIntentRef.current = null;
      clearBlobUrlCache();
    };
  }, [
    clearCollapsedOverflowCloseTimer,
    clearOverflowCloseTimer,
    clearOverflowTriangle,
  ]);

  const showTitleError = useCallback((message: string) => {
    setTitleError(message);
    if (titleErrorTimerRef.current) {
      clearTimeout(titleErrorTimerRef.current);
    }
    titleErrorTimerRef.current = setTimeout(() => {
      titleErrorTimerRef.current = null;
      setTitleError(null);
    }, 2500);
  }, []);

  noticeRef.current = (message: string) => {
    if (mountedRef.current) showTitleError(message);
  };

  saveErrorStateRef.current = (noteId: string, message: string | null) => {
    if (!mountedRef.current) return;
    setUnsavedErrorsByNote((prev) => {
      if (message === null) {
        if (!(noteId in prev)) return prev;
        const next = { ...prev };
        delete next[noteId];
        return next;
      }
      if (prev[noteId] === message) return prev;
      return { ...prev, [noteId]: message };
    });
  };

  const flushContentSave = useCallback(
    (flushCloudSync = false): Promise<boolean> => {
      if (deletingRef.current) return Promise.resolve(true);
      return contentSaver.flushAll(flushCloudSync);
    },
    [contentSaver]
  );

  // Close hover-opened overflow, cancel hover intent, and flush dirty edits when losing focus.
  useEffect(() => {
    const onBlur = () => {
      hoverIntentRef.current?.cancel();
      if (overflowModeRef.current === "hover") {
        closeOverflow(false);
      }
      if (
        collapsedOverflowModeRef.current === "hover" &&
        !collapsedOverflowHoveredRef.current
      ) {
        hideCollapsedOverflowPopup(false);
      }
      void flushContentSave(true);
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [closeOverflow, flushContentSave, hideCollapsedOverflowPopup]);

  // Flush unsaved local buffer immediately when the tray Quit action requests pre-exit flush.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      syncBridge.subscribeFlushBeforeExit(() => {
        if (!active) return;
        void flushContentSave(true);
      }).then((fn) => {
        if (active) unsub = fn;
        else fn();
      })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, [flushContentSave]);

  const scheduleContentSave = useCallback(
    (nextContent: string) => {
      const targetNoteId = currentNoteIdRef.current;
      setNote((prev) =>
        prev.meta.id === targetNoteId ? { ...prev, content: nextContent } : prev
      );
      lastTypingAtRef.current = Date.now();

      // Throttle typing heartbeat to DockManager so active typing never auto-hides the window
      const now = Date.now();
      if (now - lastActivitySentRef.current > 500) {
        lastActivitySentRef.current = now;
        void noteBridge.notifyNoteActivity(effectiveWindowLabel, true);
      }

      const urgentCloud = urgentFlushAfterSaveRef.current;
      urgentFlushAfterSaveRef.current = false;
      contentSaver.schedule(targetNoteId, nextContent, { urgentCloud });
    },
    [contentSaver, effectiveWindowLabel]
  );

  const applyWindowTabsPayload = useCallback(
    (payload: WindowTabsPayload) => {
      if (!payload || !payload.activeNote) return;
      if (payload.windowLabel && payload.windowLabel !== effectiveWindowLabel) {
        return;
      }

      const nextTabs =
        payload.tabs && payload.tabs.length > 0
          ? payload.tabs
          : toDefaultTabs(payload.activeNote);
      const isSameNote = currentNoteIdRef.current === payload.activeNote.meta.id;

      setGroupId(payload.groupId ?? null);
      setTabs(nextTabs);
      setPinned(payload.pinned);
      setCollapsed(payload.collapsed);
      setDockEdge(payload.dockEdge ?? null);
      if (!payload.dockEdge) {
        setDockVisualState("normal");
        setAutoHidePaused(false);
        setDockHandleMetrics(null);
      }
      if (!isSameNote) {
        titleEditingRef.current = false;
        setEditingTitle(false);
        setTitleDraft(payload.activeNote.meta.title);
        resetDeleteConfirm();
        deletingRef.current = false;
      } else if (!titleEditingRef.current) {
        setTitleDraft(payload.activeNote.meta.title);
      }

      setNote((prev) => {
        const same = prev.meta.id === payload.activeNote.meta.id;
        const preserveLocal =
          same && contentSaver.isBufferProtected(prev.meta.id);
        return {
          ...payload.activeNote,
          content: preserveLocal ? prev.content : payload.activeNote.content,
        };
      });
    },
    [effectiveWindowLabel, resetDeleteConfirm, contentSaver]
  );

  const refreshNoteTitles = useCallback(async () => {
    try {
      const nextTitles = await noteBridge.listNoteTitles();
      setNoteTitles((prev) =>
        prev.length === nextTitles.length &&
        prev.every((title, idx) => title === nextTitles[idx])
          ? prev
          : nextTitles
      );
    } catch {
      // Keep the previous title list when a transient IPC refresh fails.
    }
  }, []);

  const handleSwitchTab = useCallback(
    async (targetNoteId: string) => {
      closeOverflow(true);
      setMenuOpen(false);
      resetDeleteConfirm();
      if (targetNoteId === currentNoteIdRef.current) return;
      const saved = await flushContentSave(true);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        const payload = await noteBridge.switchWindowTab(
          effectiveWindowLabel,
          targetNoteId,
          visibleCountRef.current
        );
        applyWindowTabsPayload(payload);
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      effectiveWindowLabel,
      flushContentSave,
      resetDeleteConfirm,
      showTitleError,
    ]
  );

  const handleCreateTab = useCallback(async () => {
    setMenuOpen(false);
    closeOverflow(true);
    resetDeleteConfirm();
    const saved = await flushContentSave(false);
    if (!saved) {
      showTitleError(tGlobal("note.unsavedRetry"));
      return;
    }
    try {
      const nextVisibleSlots = computeVisibleSlotsForNewTab({
        tabs: tabsRef.current,
        headerContentWidth: headerContentWidthRef.current,
        docked: dockEdgeRef.current !== null,
        newTabTitle: `${tGlobal("note.defaultTitlePrefix")} 99`,
        newTabColor: note.meta.color,
      });
      const payload = await noteBridge.createTabInWindow(
        effectiveWindowLabel,
        note.meta.color,
        nextVisibleSlots
      );
      applyWindowTabsPayload(payload);
      void refreshNoteTitles();
    } catch (error) {
      showTitleError(getErrorMessage(error));
    }
  }, [
    applyWindowTabsPayload,
    closeOverflow,
    effectiveWindowLabel,
    flushContentSave,
    note.meta.color,
    refreshNoteTitles,
    resetDeleteConfirm,
    showTitleError,
  ]);

  const handleCloseTab = useCallback(
    async (targetNoteId: string) => {
      setMenuOpen(false);
      closeOverflow(true);
      resetDeleteConfirm();
      const saved = await flushContentSave(true);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        await noteBridge.closeTabInWindow(effectiveWindowLabel, targetNoteId);
        void refreshNoteTitles();
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      closeOverflow,
      effectiveWindowLabel,
      flushContentSave,
      refreshNoteTitles,
      resetDeleteConfirm,
      showTitleError,
    ]
  );

  const handleDetachTab = useCallback(
    async (targetNoteId: string, x?: number, y?: number) => {
      setMenuOpen(false);
      closeOverflow(true);
      resetDeleteConfirm();
      const saved = await flushContentSave(false);
      if (!saved) {
        showTitleError(tGlobal("note.unsavedRetry"));
        return;
      }
      try {
        const payload = await noteBridge.detachTabToWindow(
          effectiveWindowLabel,
          targetNoteId,
          x,
          y
        );
        applyWindowTabsPayload(payload);
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      effectiveWindowLabel,
      flushContentSave,
      resetDeleteConfirm,
      showTitleError,
    ]
  );

  const handleMergeAll = useCallback(async () => {
    setMenuOpen(false);
    closeOverflow(true);
    resetDeleteConfirm();
    const saved = await flushContentSave(false);
    if (!saved) {
      showTitleError(tGlobal("note.unsavedRetry"));
      return;
    }
    try {
      const payload = await noteBridge.mergeAllIntoWindow(effectiveWindowLabel);
      applyWindowTabsPayload(payload);
    } catch (error) {
      showTitleError(getErrorMessage(error));
    }
  }, [
    applyWindowTabsPayload,
    closeOverflow,
    effectiveWindowLabel,
    flushContentSave,
    resetDeleteConfirm,
    showTitleError,
  ]);

  const handleHideWindow = useCallback(() => {
    setMenuOpen(false);
    closeOverflow(false);
    resetDeleteConfirm();
    fireAndForget(
      (async () => {
        const saved = await flushContentSave(true);
        if (!saved) {
          showTitleError(tGlobal("note.unsavedRetry"));
          return;
        }
        await noteBridge.hideWindowNotes(effectiveWindowLabel);
      })()
    );
  }, [
    closeOverflow,
    effectiveWindowLabel,
    flushContentSave,
    resetDeleteConfirm,
    showTitleError,
  ]);

  const handleSwitchTabRef = useRef(handleSwitchTab);
  handleSwitchTabRef.current = handleSwitchTab;
  const handleCreateTabRef = useRef(handleCreateTab);
  handleCreateTabRef.current = handleCreateTab;
  const handleCloseTabRef = useRef(handleCloseTab);
  handleCloseTabRef.current = handleCloseTab;

  // Load all note titles for `[[` completion and wikilink existence styling.
  useEffect(() => {
    void refreshNoteTitles();
  }, [refreshNoteTitles]);

  // Keep note titles fresh when the tray menu refreshes (note created/renamed).
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        trayBridge.subscribeRefresh(() => {
          if (!active) return;
          void refreshNoteTitles();
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [refreshNoteTitles]);

  // Subscribe to multi-tab window state updates from Rust.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeWindowTabs((payload) => {
          if (!active) return;
          applyWindowTabsPayload(payload);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [applyWindowTabsPayload]);

  // Subscribe to drag-to-merge hover preview events from Rust DockManager.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeMergePreview((payload) => {
          if (!active) return;
          setMergePreview(payload.active ? payload : null);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, []);

  // Listen for Markdown insertions from the CheatSheet window.
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let rafId: number | null = null;

    fireAndForget(
      Promise.resolve(
        cheatsheetBridge.subscribeInsertMarkdown((payload) => {
          if (!active) return;
          if (collapsedRef.current) {
            setCollapsed(false);
            fireAndForget(
              noteBridge.patchWindowMeta(effectiveWindowLabel, {
                collapsed: false,
              })
            );
            fireAndForget(
              noteBridge.setWindowHeight(
                noteWidthRef.current,
                expandedHeightRef.current
              )
            );
            if (rafId !== null) window.cancelAnimationFrame(rafId);
            rafId = window.requestAnimationFrame(() => {
              rafId = null;
              if (!active) return;
              editorRef.current?.insertMarkdown(payload);
            });
            return;
          }
          editorRef.current?.insertMarkdown(payload);
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    return () => {
      active = false;
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      unsub?.();
    };
  }, [effectiveWindowLabel]);

  // Capture-phase keyboard shortcuts (before CodeMirror handles them):
  // Ctrl/Cmd+/, Ctrl/Cmd+T, Ctrl/Cmd+W, Ctrl+Tab / Ctrl+Shift+Tab, Ctrl/Cmd+1..9.
  useEffect(() => {
    const isMac =
      typeof navigator !== "undefined" &&
      /Mac|iPhone|iPad/i.test(navigator.platform);
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      const primaryMod = isMac
        ? e.metaKey && !e.ctrlKey
        : e.ctrlKey && !e.metaKey;

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        (e.key === "/" || e.code === "Slash")
      ) {
        e.preventDefault();
        e.stopPropagation();
        fireAndForget(cheatsheetBridge.openWindow());
        return;
      }

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        (e.key.toLowerCase() === "t" || e.code === "KeyT")
      ) {
        e.preventDefault();
        e.stopPropagation();
        void handleCreateTabRef.current();
        return;
      }

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        (e.key.toLowerCase() === "w" || e.code === "KeyW")
      ) {
        e.preventDefault();
        e.stopPropagation();
        void handleCloseTabRef.current(currentNoteIdRef.current);
        return;
      }

      if (
        e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key === "Tab" &&
        tabsRef.current.length >= 2
      ) {
        e.preventDefault();
        e.stopPropagation();
        const list = tabsRef.current;
        const curIdx = list.findIndex((t) => t.id === currentNoteIdRef.current);
        const baseIdx = curIdx >= 0 ? curIdx : 0;
        const nextIdx = e.shiftKey
          ? (baseIdx - 1 + list.length) % list.length
          : (baseIdx + 1) % list.length;
        const target = list[nextIdx];
        if (target) {
          void handleSwitchTabRef.current(target.id);
        }
        return;
      }

      if (
        primaryMod &&
        !e.altKey &&
        !e.shiftKey &&
        tabsRef.current.length >= 2
      ) {
        let digit: number | null = null;
        if (/^[1-9]$/.test(e.key)) {
          digit = Number(e.key);
        } else if (/^Digit[1-9]$/.test(e.code)) {
          digit = Number(e.code.slice(5));
        }
        if (digit !== null) {
          e.preventDefault();
          e.stopPropagation();
          const target = tabsRef.current[digit - 1];
          if (target) {
            void handleSwitchTabRef.current(target.id);
          }
        }
      }
    };
    window.addEventListener("keydown", onCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onCaptureKeyDown, true);
    };
  }, []);

  // Graceful close handshake from Rust: flush local writes & pending backups,
  // then acknowledge so Rust can destroy the WebView (timeout is backend-side).
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      noteBridge
        .subscribeWindowCloseFlush((token) => {
          if (!active) return;
          void noteBridge.ackWindowCloseFlush(token).catch(() => {});
          fireAndForget(
            (async () => {
              try {
                await contentSaver.flushAll(true);
              } finally {
                await noteBridge.confirmWindowClose(token).catch(() => {});
              }
            })()
          );
        })
        .then((fn) => {
          if (active) unsub = fn;
          else fn();
        })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, [contentSaver]);

  // Flush unsaved content on window unload / component unmount
  useEffect(() => {
    mountedRef.current = true;
    contentSaver.resume();
    const onBeforeUnload = () => {
      void flushContentSave(true);
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => {
      mountedRef.current = false;
      window.removeEventListener("beforeunload", onBeforeUnload);
      contentSaver.dispose();
      if (confirmTimerRef.current) {
        clearTimeout(confirmTimerRef.current);
        confirmTimerRef.current = null;
      }
      if (titleErrorTimerRef.current) {
        clearTimeout(titleErrorTimerRef.current);
        titleErrorTimerRef.current = null;
      }
      titleDragCleanupRef.current?.();
      titleDragCleanupRef.current = null;
      tabDragCleanupRef.current?.();
      tabDragCleanupRef.current = null;
    };
  }, [contentSaver, flushContentSave]);

  // Sync dock state from Rust DockManager (single source of truth)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    const applyDockState = (state: DockStatePayload) => {
      if (!mounted || !state) return;
      setDockEdge(state.dockEdge);
      setDockVisualState(state.visualState);
      setAutoHidePaused(state.autoHidePaused);
      if (state.dockHideMode !== undefined) {
        setDockHideMode(state.dockHideMode);
      }
      if (state.visualState === "hidden") {
        setDockHandleMetrics((prev) => ({
          offset: state.handleOffset ?? prev?.offset,
          length:
            state.handleLength ?? prev?.length ?? dockHandleLengthRef.current,
          thickness:
            state.handleThickness ??
            prev?.thickness ??
            dockPeekWidthRef.current,
        }));
      } else {
        setDockHandleMetrics(null);
      }
      setNote((prev) =>
        prev.meta.dockEdge === state.dockEdge
          ? prev
          : { ...prev, meta: { ...prev.meta, dockEdge: state.dockEdge } }
      );
    };

    if (!hasInitialDockStateRef.current) {
      fireAndForget(
        Promise.resolve(noteBridge.getDockState(effectiveWindowLabel)).then(
          applyDockState
        )
      );
    } else {
      hasInitialDockStateRef.current = false;
    }

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeDockState(effectiveWindowLabel, applyDockState)
      ).then((fn) => {
        if (typeof fn !== "function") return;
        if (mounted) {
          unsub = fn;
        } else {
          fn();
        }
      })
    );

    return () => {
      mounted = false;
      unsub?.();
    };
  }, [effectiveWindowLabel]);

  // Keep title and content in sync with external edits (file explorer / Obsidian)
  useEffect(() => {
    let mounted = true;
    let unsub: (() => void) | undefined;

    fireAndForget(
      Promise.resolve(
        noteBridge.subscribeNoteUpdated(note.meta.id, (payload) => {
          if (!mounted) return;
          const pendingContent = contentSaver.getPendingContent(
            payload.noteId
          );
          if (
            shouldCreateRemotePullConflictCopy(
              payload.source,
              payload.content,
              pendingContent
            )
          ) {
            fireAndForget(
              (async () => {
                const result = await contentSaver.runConflictBackup(
                  payload.noteId,
                  async (bufferContent) => {
                    const existingTitles = await noteBridge
                      .listNoteTitles()
                      .catch(() => []);
                    const title = buildLocalConflictCopyTitle(
                      payload.title,
                      existingTitles
                    );
                    await noteBridge.createNote(
                      { title, content: bufferContent },
                      { openWindow: false }
                    );
                  }
                );
                if (!mounted) return;

                if (result.backedUp) {
                  showTitleError(
                    tGlobal("note.remoteConflictSaved")
                  );
                  if (currentNoteIdRef.current === payload.noteId) {
                    if (!titleEditingRef.current) {
                      setTitleDraft(payload.title);
                    }
                    setTabs((prev) =>
                      prev.some(
                        (t) => t.id === payload.noteId && t.title !== payload.title
                      )
                        ? prev.map((t) =>
                            t.id === payload.noteId
                              ? { ...t, title: payload.title }
                              : t
                          )
                        : prev
                    );
                    if (!result.hasNewerPending) {
                      fireAndForget(
                        noteBridge
                          .getNote(payload.noteId)
                          .then((fresh) => {
                            if (
                              !mounted ||
                              currentNoteIdRef.current !== fresh.meta.id
                            ) {
                              return;
                            }
                            setNote((prev) =>
                              prev.meta.id === fresh.meta.id &&
                              !contentSaver.isBufferProtected(fresh.meta.id)
                                ? fresh
                                : prev
                            );
                          })
                          .catch(() => {})
                      );
                    }
                  }
                } else {
                  if (
                    result.restored &&
                    currentNoteIdRef.current === payload.noteId
                  ) {
                    const restoredContent = contentSaver.getPendingContent(
                      payload.noteId
                    );
                    if (restoredContent !== null) {
                      setNote((prev) =>
                        prev.meta.id === payload.noteId
                          ? { ...prev, content: restoredContent }
                          : prev
                      );
                    }
                  }
                  showTitleError(
                    tGlobal("note.remoteConflictSaveFailed")
                  );
                }
              })()
            );
            return;
          }

          if (currentNoteIdRef.current === payload.noteId && !titleEditingRef.current) {
            setTitleDraft(payload.title);
          }
          setTabs((prev) =>
            prev.some((t) => t.id === payload.noteId && t.title !== payload.title)
              ? prev.map((t) =>
                  t.id === payload.noteId ? { ...t, title: payload.title } : t
                )
              : prev
          );
          const remoteContent =
            typeof payload.content === "string" ? payload.content : null;
          setNote((prev) => {
            const canSyncContent =
              remoteContent !== null &&
              prev.meta.id === payload.noteId &&
              !contentSaver.isBufferProtected(payload.noteId);
            const nextContent = canSyncContent
              ? remoteContent
              : prev.content;
            if (
              prev.meta.title === payload.title &&
              prev.content === nextContent
            ) {
              return prev;
            }
            return {
              ...prev,
              meta: { ...prev.meta, title: payload.title },
              content: nextContent,
            };
          });
        })
      ).then((fn) => {
        if (typeof fn !== "function") return;
        if (mounted) {
          unsub = fn;
        } else {
          fn();
        }
      })
    );

    return () => {
      mounted = false;
      unsub?.();
    };
  }, [note.meta.id, contentSaver, showTitleError]);

  const commitNoteFontSize = useCallback((size: number) => {
    fireAndForget(settingsBridge.updateNoteFontSize(size));
  }, []);

  const noteFontMeasureReadyRef = useRef(false);
  useLayoutEffect(() => {
    if (!noteFontMeasureReadyRef.current) {
      noteFontMeasureReadyRef.current = true;
      return;
    }
    editorRef.current?.requestMeasure({ preserveScroll: true });
  }, [noteFontSize]);

  const { fontBadge: noteFontBadge, isSavePending: isNoteFontSavePending } =
    useEditorFontZoom({
      fontSize: noteFontSize,
      min: MIN_NOTE_FONT_SIZE,
      max: MAX_NOTE_FONT_SIZE,
      defaultSize: DEFAULT_NOTE_FONT_SIZE,
      disabled: collapsed || dockVisualState === "hidden",
      onChange: setNoteFontSize,
      onCommit: commitNoteFontSize,
    });

  // Sync global shortcuts, dock dimensions, font size, and newNoteMode from settings snapshot and live changes
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    let updatedByEvent = false;
    let lastNotesDir: string | undefined;

    fireAndForget(
      Promise.resolve(
        settingsBridge.subscribeSettingsChanged((snapshot) => {
          if (!active || !snapshot) return;
          updatedByEvent = true;
          setShortcuts(snapshot.shortcuts);
          setNewNoteMode(snapshot.newNoteMode);
          if (typeof snapshot.welcomeCloudGuideDismissed === "boolean") {
            setWelcomeCloudGuideDismissed(snapshot.welcomeCloudGuideDismissed);
          }
          if (snapshot.dockHideMode) {
            setDockHideMode(snapshot.dockHideMode);
          }
          if (typeof snapshot.dockPeekWidth === "number") {
            setDockPeekWidth(snapshot.dockPeekWidth);
          }
          if (typeof snapshot.dockHandleLength === "number") {
            setDockHandleLength(snapshot.dockHandleLength);
          }
          if (
            typeof snapshot.noteFontSize === "number" &&
            !isNoteFontSavePending()
          ) {
            setNoteFontSize(clampNoteFontSize(snapshot.noteFontSize));
          }
          if (lastNotesDir !== undefined && snapshot.notesDir !== lastNotesDir) {
            noteBridge.clearImageCache();
            void refreshNoteTitles();
          }
          lastNotesDir = snapshot.notesDir;
        })
      ).then((off) => {
        if (typeof off !== "function") return;
        if (active) {
          unsub = off;
        } else {
          off();
        }
      })
    );

    fireAndForget(
      Promise.resolve(settingsBridge.getSettings()).then((snapshot) => {
        if (active && snapshot && !updatedByEvent) {
          setNewNoteMode(snapshot.newNoteMode);
          if (typeof snapshot.welcomeCloudGuideDismissed === "boolean") {
            setWelcomeCloudGuideDismissed(snapshot.welcomeCloudGuideDismissed);
          }
          if (!initialShortcuts) {
            setShortcuts(snapshot.shortcuts);
          }
          if (
            initialDockHideMode === undefined &&
            !initialDockState?.dockHideMode &&
            snapshot.dockHideMode
          ) {
            setDockHideMode(snapshot.dockHideMode);
          }
          if (
            initialDockPeekWidth === undefined &&
            typeof snapshot.dockPeekWidth === "number"
          ) {
            setDockPeekWidth(snapshot.dockPeekWidth);
          }
          if (
            initialDockHandleLength === undefined &&
            typeof snapshot.dockHandleLength === "number"
          ) {
            setDockHandleLength(snapshot.dockHandleLength);
          }
          if (
            initialNoteFontSize === undefined &&
            typeof snapshot.noteFontSize === "number" &&
            !isNoteFontSavePending()
          ) {
            setNoteFontSize(clampNoteFontSize(snapshot.noteFontSize));
          }
          lastNotesDir = snapshot.notesDir;
        }
      })
    );

    return () => {
      active = false;
      unsub?.();
    };
  }, [
    initialDockHandleLength,
    initialDockHideMode,
    initialDockPeekWidth,
    initialDockState?.dockHideMode,
    initialNoteFontSize,
    initialShortcuts,
    isNoteFontSavePending,
    refreshNoteTitles,
  ]);

  const syncAlert = useMemo(
    () => evaluateStickySyncAlert(syncSnapshot, t),
    [syncSnapshot, t]
  );
  const showWelcomeGuide = useMemo(
    () =>
      !syncAlert &&
      shouldShowWelcomeCloudGuide(syncSnapshot, welcomeCloudGuideDismissed),
    [syncAlert, syncSnapshot, welcomeCloudGuideDismissed]
  );
  const normalSyncTooltip = useMemo(
    () => (syncAlert ? null : formatNormalSyncTooltip(syncSnapshot, t)),
    [syncAlert, syncSnapshot, t]
  );

  // Subscribe to cloud sync snapshot so header dot reacts immediately to auth/sync alerts
  useEffect(() => {
    let active = true;
    let unsub: (() => void) | undefined;
    fireAndForget(
      syncBridge.getSnapshot().then((snap) => {
        if (active) setSyncSnapshot(snap);
      })
    );
    fireAndForget(
      syncBridge
        .subscribeSyncChanged((snap) => {
          if (active) setSyncSnapshot(snap);
        })
        .then((fn) => {
          if (active) unsub = fn;
          else fn();
        })
    );
    return () => {
      active = false;
      unsub?.();
    };
  }, []);

  const clearSyncAlertTimers = useCallback(() => {
    if (syncAlertOpenTimerRef.current) {
      clearTimeout(syncAlertOpenTimerRef.current);
      syncAlertOpenTimerRef.current = null;
    }
    if (syncAlertCloseTimerRef.current) {
      clearTimeout(syncAlertCloseTimerRef.current);
      syncAlertCloseTimerRef.current = null;
    }
  }, []);

  const clearWelcomeGuideTimers = useCallback(() => {
    if (welcomeGuideOpenTimerRef.current) {
      clearTimeout(welcomeGuideOpenTimerRef.current);
      welcomeGuideOpenTimerRef.current = null;
    }
    if (welcomeGuideCloseTimerRef.current) {
      clearTimeout(welcomeGuideCloseTimerRef.current);
      welcomeGuideCloseTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    return () => {
      clearSyncAlertTimers();
      clearWelcomeGuideTimers();
    };
  }, [clearSyncAlertTimers, clearWelcomeGuideTimers]);

  useEffect(() => {
    if (!syncAlert) {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    }
  }, [clearSyncAlertTimers, syncAlert, updateCollapsedPopupKind]);

  useEffect(() => {
    if (!showWelcomeGuide) {
      clearWelcomeGuideTimers();
      setWelcomeGuideOpen(false);
      if (collapsedPopupKindRef.current === "welcome-guide") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
    }
  }, [clearWelcomeGuideTimers, showWelcomeGuide, updateCollapsedPopupKind]);

  useEffect(() => {
    if (!welcomeGuideOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (
        (welcomeGuidePopoverRef.current &&
          target &&
          welcomeGuidePopoverRef.current.contains(target)) ||
        (welcomeGuideDotRef.current &&
          target &&
          welcomeGuideDotRef.current.contains(target))
      ) {
        return;
      }
      setWelcomeGuideOpen(false);
    };
    window.addEventListener("mousedown", onMouseDown);
    return () => window.removeEventListener("mousedown", onMouseDown);
  }, [welcomeGuideOpen]);

  useEffect(() => {
    if (!syncAlertOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (
        (syncAlertPopoverRef.current &&
          target &&
          syncAlertPopoverRef.current.contains(target)) ||
        (syncAlertDotRef.current &&
          target &&
          syncAlertDotRef.current.contains(target))
      ) {
        return;
      }
      setSyncAlertOpen(false);
    };
    window.addEventListener("mousedown", onMouseDown);
    return () => window.removeEventListener("mousedown", onMouseDown);
  }, [syncAlertOpen]);

  // Listen for actions and close notifications from the collapsed external note-popup window
  useEffect(() => {
    let active = true;
    let unsubAction: (() => void) | undefined;
    let unsubClosed: (() => void) | undefined;

    fireAndForget(
      notePopupBridge
        .subscribeAction((action) => {
          if (active) popupActionHandlersRef.current(action);
        })
        .then((fn) => {
          if (active) unsubAction = fn;
          else fn();
        })
    );

    fireAndForget(
      notePopupBridge
        .subscribeClosed((payload) => {
          if (!active || payload.ownerLabel !== effectiveWindowLabel) return;
          syncAlertPopupHoveredRef.current = false;
          collapsedOverflowModeRef.current = "closed";
          collapsedOverflowHoveredRef.current = false;
          clearCollapsedOverflowCloseTimer();
          updateCollapsedPopupKind(null);
        })
        .then((fn) => {
          if (active) unsubClosed = fn;
          else fn();
        })
    );

    return () => {
      active = false;
      unsubAction?.();
      unsubClosed?.();
    };
  }, [
    clearCollapsedOverflowCloseTimer,
    effectiveWindowLabel,
    updateCollapsedPopupKind,
  ]);

  // Hold docked window open while popover menu, overflow dropdown, sync alert, or title editing is active
  useEffect(() => {
    fireAndForget(
      noteBridge.notifyNoteActivity(
        effectiveWindowLabel,
        false,
        menuOpen ||
          editingTitle ||
          overflowOpen ||
          syncAlertOpen ||
          collapsedPopupKind !== null
      )
    );
  }, [
    collapsedPopupKind,
    editingTitle,
    effectiveWindowLabel,
    menuOpen,
    overflowOpen,
    syncAlertOpen,
  ]);

  const handleSelectionHoldChange = useCallback(
    (holding: boolean) => {
      fireAndForget(
        noteBridge.notifyNoteActivity(
          effectiveWindowLabel,
          false,
          undefined,
          holding
        )
      );
    },
    [effectiveWindowLabel]
  );

  // Focus and select the title input whenever title editing starts (also handles autoFocusTitle on mount)
  useEffect(() => {
    if (!editingTitle) return;
    const input = titleInputRef.current;
    if (!input) return;

    input.focus();
    input.select();
    const raf = window.requestAnimationFrame(() => {
      input.focus();
      input.select();
    });
    const timer = setTimeout(() => {
      if (document.activeElement !== input) {
        input.focus();
        input.select();
      }
    }, 50);

    return () => {
      window.cancelAnimationFrame(raf);
      clearTimeout(timer);
    };
  }, [editingTitle]);

  const beginTitleEdit = useCallback(() => {
    hoverIntentRef.current?.cancel();
    titleEditingRef.current = true;
    setTitleDraft(note.meta.title);
    setEditingTitle(true);
  }, [note.meta.title]);

  const handleTitleMouseDown = useCallback(
    (event: ReactMouseEvent<HTMLButtonElement>) => {
      event.stopPropagation();
      if (event.button !== 0 || event.detail > 1) return;

      titleDragCleanupRef.current?.();

      const startX = event.clientX;
      const startY = event.clientY;
      const cleanup = () => {
        window.removeEventListener("mousemove", onMouseMove);
        window.removeEventListener("mouseup", onMouseUp);
        window.removeEventListener("blur", onMouseUp);
        if (titleDragCleanupRef.current === cleanup) {
          titleDragCleanupRef.current = null;
        }
      };

      const onMouseMove = (moveEvent: MouseEvent) => {
        if ((moveEvent.buttons & 1) === 0) {
          cleanup();
          return;
        }
        const dist = Math.hypot(
          moveEvent.clientX - startX,
          moveEvent.clientY - startY
        );
        if (dist >= 4) {
          cleanup();
          fireAndForget(noteBridge.startWindowDragging());
        }
      };

      const onMouseUp = () => {
        cleanup();
      };

      titleDragCleanupRef.current = cleanup;
      window.addEventListener("mousemove", onMouseMove);
      window.addEventListener("mouseup", onMouseUp);
      window.addEventListener("blur", onMouseUp);
    },
    []
  );

  // Drag-to-reorder between top tabs & drag-out-to-detach for both top tabs and overflow dropdown items
  const handleTabPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLElement>, tabId: string) => {
      if (event.button !== 0 || editingTitle) return;
      if (
        (event.target as HTMLElement).closest(
          "[data-tab-close], button, input"
        )
      ) {
        return;
      }
      event.stopPropagation();

      tabDragCleanupRef.current?.();

      const pointerId = event.pointerId;
      const startX = event.clientX;
      const startY = event.clientY;
      let started = false;
      let detachReady = false;
      let dropTargetId: string | null = null;
      let dropSide: "before" | "after" | null = null;
      let capturedOnRoot = false;

      const releaseCapture = () => {
        if (!capturedOnRoot) return;
        capturedOnRoot = false;
        try {
          windowRootRef.current?.releasePointerCapture(pointerId);
        } catch {
          // ignore if capture was already released
        }
      };

      const cleanup = () => {
        releaseCapture();
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", onPointerUp);
        window.removeEventListener("pointercancel", onPointerCancel);
        window.removeEventListener("blur", onPointerCancel);
        if (tabDragCleanupRef.current === cleanup) {
          tabDragCleanupRef.current = null;
        }
      };

      const computeTopTabDrop = (
        clientX: number,
        clientY: number
      ): { targetId: string | null; side: "before" | "after" | null } => {
        if (clientY < -8 || clientY > 56) {
          return { targetId: null, side: null };
        }
        const headerEl = headerRef.current;
        if (!headerEl) return { targetId: null, side: null };
        const tabNodes = Array.from(
          headerEl.querySelectorAll<HTMLElement>("[data-top-tab-id]")
        );
        for (const node of tabNodes) {
          const rect = node.getBoundingClientRect();
          if (clientX >= rect.left - 4 && clientX <= rect.right + 4) {
            const candidateId = node.dataset.topTabId ?? null;
            if (!candidateId || candidateId === tabId) {
              return { targetId: null, side: null };
            }
            const side =
              clientX < rect.left + rect.width / 2 ? "before" : "after";
            return { targetId: candidateId, side };
          }
        }
        return { targetId: null, side: null };
      };

      const onPointerMove = (moveEvent: PointerEvent) => {
        if (moveEvent.pointerId !== pointerId) return;
        if ((moveEvent.buttons & 1) === 0) {
          cleanup();
          setTabDrag(null);
          return;
        }
        const dist = Math.hypot(
          moveEvent.clientX - startX,
          moveEvent.clientY - startY
        );
        if (!started) {
          if (dist < TAB_DRAG_THRESHOLD_PX) return;
          started = true;
          closeOverflow(false);
          hideCollapsedOverflowPopup(false);
          setMenuOpen(false);
          resetDeleteConfirm();
          try {
            windowRootRef.current?.setPointerCapture(pointerId);
            capturedOnRoot = true;
          } catch {
            // Pointer capture may fail in synthetic test environments; window listeners remain active.
          }
        }

        const isOutside =
          moveEvent.clientX < -TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientX >
            window.innerWidth + TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientY < -TAB_DETACH_OUTSIDE_MARGIN_PX ||
          moveEvent.clientY >
            window.innerHeight + TAB_DETACH_OUTSIDE_MARGIN_PX;

        if (isOutside) {
          detachReady = true;
          dropTargetId = null;
          dropSide = null;
        } else {
          detachReady = false;
          const drop = computeTopTabDrop(moveEvent.clientX, moveEvent.clientY);
          dropTargetId = drop.targetId;
          dropSide = drop.side;
        }

        setTabDrag({
          draggedId: tabId,
          started: true,
          detachReady,
          dropTargetId,
          dropSide,
        });
      };

      const onPointerUp = (upEvent: PointerEvent) => {
        if (upEvent.pointerId !== pointerId) return;
        cleanup();
        setTabDrag(null);

        if (!started) {
          void handleSwitchTab(tabId);
          return;
        }

        if (detachReady && tabsRef.current.length >= 2) {
          const dropX = Math.round(upEvent.screenX - 80);
          const dropY = Math.max(0, Math.round(upEvent.screenY - 18));
          void handleDetachTab(tabId, dropX, dropY);
          return;
        }

        if (dropTargetId && dropSide) {
          const currentIds = tabsRef.current.map((t) => t.id);
          const withoutDragged = currentIds.filter((id) => id !== tabId);
          const targetIdx = withoutDragged.indexOf(dropTargetId);
          if (targetIdx >= 0) {
            const insertAt = dropSide === "before" ? targetIdx : targetIdx + 1;
            withoutDragged.splice(insertAt, 0, tabId);
            const changed = withoutDragged.some(
              (id, idx) => id !== currentIds[idx]
            );
            if (changed) {
              void flushContentSave();
              fireAndForget(
                noteBridge
                  .reorderWindowTabs(effectiveWindowLabel, withoutDragged)
                  .then(applyWindowTabsPayload)
              );
            }
          }
        }
      };

      const onPointerCancel = () => {
        cleanup();
        setTabDrag(null);
      };

      tabDragCleanupRef.current = cleanup;
      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", onPointerUp);
      window.addEventListener("pointercancel", onPointerCancel);
      window.addEventListener("blur", onPointerCancel);
    },
    [
      applyWindowTabsPayload,
      closeOverflow,
      editingTitle,
      effectiveWindowLabel,
      flushContentSave,
      handleDetachTab,
      handleSwitchTab,
      hideCollapsedOverflowPopup,
      resetDeleteConfirm,
    ]
  );

  // Close popovers on outside click; handle F2 (rename) and Esc (overflow -> menu -> quick-hide docked note)
  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as Node | null;
      if (!target) return;
      if (
        menuOpen &&
        menuPopoverRef.current &&
        !menuPopoverRef.current.contains(target) &&
        !moreButtonRef.current?.contains(target)
      ) {
        setMenuOpen(false);
        resetDeleteConfirm();
      }
      if (
        overflowOpen &&
        overflowPopoverRef.current &&
        !overflowPopoverRef.current.contains(target) &&
        !overflowButtonRef.current?.contains(target)
      ) {
        closeOverflow(false);
      }
      if (
        collapsedPopupKindRef.current === "overflow-tabs" &&
        !overflowButtonRef.current?.contains(target)
      ) {
        hideCollapsedOverflowPopup(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.key === "F2" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.isComposing
      ) {
        if (!editingTitle) {
          e.preventDefault();
          setMenuOpen(false);
          closeOverflow(false);
          hideCollapsedOverflowPopup(false);
          resetDeleteConfirm();
          beginTitleEdit();
        }
        return;
      }
      if (e.key !== "Escape") return;
      if (overflowOpen) {
        closeOverflow(false);
        return;
      }
      if (collapsedPopupKindRef.current === "overflow-tabs") {
        hideCollapsedOverflowPopup(true);
        return;
      }
      if (menuOpen) {
        setMenuOpen(false);
        resetDeleteConfirm();
        return;
      }
      if (editingTitle) return;
      if (dockEdge && dockVisualState === "expanded") {
        fireAndForget(noteBridge.hideDockedNote(effectiveWindowLabel));
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [
    beginTitleEdit,
    closeOverflow,
    dockEdge,
    dockVisualState,
    editingTitle,
    effectiveWindowLabel,
    hideCollapsedOverflowPopup,
    menuOpen,
    overflowOpen,
    resetDeleteConfirm,
  ]);

  const cancelTitleEdit = useCallback(() => {
    titleEditingRef.current = false;
    setTitleDraft(note.meta.title);
    setEditingTitle(false);
  }, [note.meta.title]);

  const commitTitleEdit = useCallback(async () => {
    if (!titleEditingRef.current) return;
    titleEditingRef.current = false;
    setEditingTitle(false);

    const originalTitle = note.meta.title;
    if (titleDraft.trim() === originalTitle) {
      setTitleDraft(originalTitle);
      return;
    }

    try {
      const updated = await noteBridge.renameNote(note.meta.id, titleDraft);
      if (currentNoteIdRef.current === updated.meta.id) {
        setTitleDraft(updated.meta.title);
        setTitleError(null);
      }
      setNote((prev) =>
        prev.meta.id === updated.meta.id
          ? {
              ...prev,
              meta: { ...prev.meta, title: updated.meta.title },
            }
          : prev
      );
      setTabs((prev) =>
        prev.map((t) =>
          t.id === updated.meta.id ? { ...t, title: updated.meta.title } : t
        )
      );
      await refreshNoteTitles();
    } catch (error) {
      // Keep the user's draft title and remain in edit mode so they can fix it without retyping.
      if (currentNoteIdRef.current === note.meta.id) {
        titleEditingRef.current = true;
        setEditingTitle(true);
      }
      showTitleError(getErrorMessage(error));
    }
  }, [
    note.meta.id,
    note.meta.title,
    refreshNoteTitles,
    showTitleError,
    titleDraft,
  ]);

  const handleTitleKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      void commitTitleEdit();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancelTitleEdit();
    }
  };

  const handleNewNote = async () => {
    try {
      if (newNoteMode === "tab") {
        await handleCreateTab();
        return;
      }
      await noteBridge.createNote({
        color: note.meta.color,
        anchorNoteId: note.meta.id,
      });
      await refreshNoteTitles();
    } catch (error) {
      showTitleError(getErrorMessage(error));
    }
  };

  const handleTogglePin = async () => {
    const nextPinned = !pinned;
    setPinned(nextPinned);
    try {
      const payload = await noteBridge.patchWindowMeta(effectiveWindowLabel, {
        pinned: nextPinned,
      });
      applyWindowTabsPayload(payload);
    } catch (error) {
      setPinned(!nextPinned);
      showTitleError(getErrorMessage(error));
    }
  };

  const handleToggleDock = async () => {
    const updated = await noteBridge.toggleNoteDock(effectiveWindowLabel);
    setNote((prev) =>
      prev.meta.id === updated.meta.id ? { ...prev, meta: updated.meta } : prev
    );
    const nextEdge = updated.meta.dockEdge ?? null;
    setDockEdge(nextEdge);
    setDockVisualState(nextEdge ? "expanded" : "normal");
    if (!nextEdge) {
      setAutoHidePaused(false);
    }
  };

  const handleToggleAutoHidePause = async () => {
    const next = await noteBridge.toggleDockAutoHidePause(effectiveWindowLabel);
    setAutoHidePaused(next.autoHidePaused);
    setDockEdge(next.dockEdge);
    setDockVisualState(next.visualState);
    setNote((prev) =>
      prev.meta.dockEdge === next.dockEdge
        ? prev
        : { ...prev, meta: { ...prev.meta, dockEdge: next.dockEdge } }
    );
  };

  const handleToggleCollapse = async () => {
    setMenuOpen(false);
    closeOverflow(false);
    hideCollapsedOverflowPopup(false);
    if (collapsedPopupKindRef.current !== null) {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    resetDeleteConfirm();
    const nextCollapsed = !collapsed;
    if (
      nextCollapsed &&
      typeof window !== "undefined" &&
      window.innerHeight > 60
    ) {
      expandedHeightRef.current = Math.max(window.innerHeight, 220);
    }
    setCollapsed(nextCollapsed);
    try {
      const payload = await noteBridge.patchWindowMeta(effectiveWindowLabel, {
        collapsed: nextCollapsed,
      });
      applyWindowTabsPayload(payload);
      await noteBridge.setWindowHeight(
        payload.activeNote.meta.width,
        nextCollapsed ? 44 : expandedHeightRef.current
      );
    } catch (error) {
      setCollapsed(!nextCollapsed);
      showTitleError(getErrorMessage(error));
    }
  };

  const handleColorChange = async (color: NoteColor) => {
    setMenuOpen(false);
    resetDeleteConfirm();
    const updated = await noteBridge.patchNote(note.meta.id, { color });
    setNote((prev) =>
      prev.meta.id === updated.meta.id ? { ...prev, meta: updated.meta } : prev
    );
    setTabs((prev) =>
      prev.map((t) => (t.id === updated.meta.id ? { ...t, color } : t))
    );
  };

  const handleDelete = async () => {
    if (!confirmDelete) {
      setConfirmDelete(true);
      if (confirmTimerRef.current) clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = setTimeout(() => {
        confirmTimerRef.current = null;
        setConfirmDelete(false);
      }, 2500);
      return;
    }
    deletingRef.current = true;
    contentSaver.discardNote(note.meta.id);
    resetDeleteConfirm();
    setMenuOpen(false);
    closeOverflow(false);
    try {
      await noteBridge.deleteNote(note.meta.id);
      void refreshNoteTitles();
    } catch (error) {
      deletingRef.current = false;
      showTitleError(getErrorMessage(error));
    }
  };

  const handleOpenLink = useCallback((url: string) => {
    void noteBridge.openExternalUrl(url);
  }, []);

  const handleOpenWikilink = useCallback(
    async (target: string) => {
      try {
        await noteBridge.openOrCreateWikilink(target, note.meta.id);
        await refreshNoteTitles();
      } catch (error) {
        showTitleError(getErrorMessage(error));
      }
    },
    [note.meta.id, refreshNoteTitles, showTitleError]
  );

  const handlePasteImage = useCallback(
    async (mimeType: string, bytes: Uint8Array): Promise<string | null> => {
      try {
        const prepared = await preparePastedImage(mimeType, bytes);
        const result = await noteBridge.savePastedImage(
          prepared.mimeType,
          prepared.bytes
        );
        urgentFlushAfterSaveRef.current = true;
        if (prepared.exceedsCloudLimit) {
          const syncSnap = await syncBridge.getSnapshot().catch(() => null);
          if (syncSnap?.loggedIn && syncSnap.syncEnabled) {
            showTitleError(tGlobal("note.imageTooLargeLocalOnly"));
          }
        }
        return result.relPath;
      } catch (error) {
        if (error instanceof ImageTooLargeError) {
          showTitleError(tGlobal("note.imageTooLargeLocalLimit"));
          return null;
        }
        if (error instanceof SvgImageUnsupportedError) {
          showTitleError(tGlobal("note.svgImageUnsupported"));
          return null;
        }
        showTitleError(tGlobal("note.pasteImageFailed", { error: getErrorMessage(error) }));
        return null;
      }
    },
    [showTitleError]
  );

  const handleResolveImageSrc = useCallback(
    async (src: string): Promise<string | null> => {
      try {
        return await noteBridge.readNoteImage(src);
      } catch {
        return null;
      }
    },
    []
  );

  const handleFoldedHeadingsChange = useCallback(
    (foldedHeadings: string[]) => {
      setNote((prev) =>
        prev.meta.id === note.meta.id
          ? {
              ...prev,
              meta: { ...prev.meta, foldedHeadings },
            }
          : prev
      );
      fireAndForget(noteBridge.patchNote(note.meta.id, { foldedHeadings }));
    },
    [note.meta.id]
  );

  const isDockedHidden = dockVisualState === "hidden" && dockEdge !== null;
  const showStripDockOverlay = isDockedHidden && dockHideMode === "strip";
  const isWindowsNativeDockHandle =
    isTauriRuntime() &&
    typeof navigator !== "undefined" &&
    /Win/i.test(navigator.userAgent);
  const showWebDockHandleOverlay =
    isDockedHidden && dockHideMode === "tag" && !isWindowsNativeDockHandle;
  const tagThickness = dockHandleMetrics?.thickness ?? dockPeekWidth;
  const tagLength = dockHandleMetrics?.length ?? dockHandleLength;
  const tagOffset = dockHandleMetrics?.offset;
  const tagRadius = Math.min(6, Math.max(2, tagThickness));

  const dockHandleGradient = (() => {
    if (!showWebDockHandleOverlay || tabs.length < 2) return undefined;
    const angle = dockEdge === "top" ? "90deg" : "180deg";
    const step = 100 / tabs.length;
    const stops = tabs
      .map((tab, idx) => {
        const edgeColor = (NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow)
          .headerBg;
        const start = +(idx * step).toFixed(2);
        const end = +((idx + 1) * step).toFixed(2);
        return `${edgeColor} ${start}% ${end}%`;
      })
      .join(", ");
    return `linear-gradient(${angle}, ${stops})`;
  })();

  const themeVars = {
    backgroundColor: theme.bg,
    color: theme.text,
    border: showWebDockHandleOverlay ? "none" : `1px solid ${theme.border}`,
    "--dn-bg": theme.bg,
    "--dn-border": theme.border,
    "--dn-text": theme.text,
    "--dn-muted": theme.muted,
    "--dn-code-bg": theme.isDark
      ? "rgba(255, 255, 255, 0.12)"
      : "rgba(0, 0, 0, 0.08)",
    "--dn-quote-border": theme.isDark
      ? "rgba(255, 255, 255, 0.28)"
      : "rgba(0, 0, 0, 0.22)",
    "--dn-scrollbar": theme.isDark
      ? "rgba(255, 255, 255, 0.22)"
      : "rgba(0, 0, 0, 0.16)",
    "--dn-accent": theme.accent,
    "--dn-font-size": `${noteFontSize}px`,
    "--dn-highlight-bg": theme.isDark
      ? "rgba(250, 204, 21, 0.28)"
      : "rgba(250, 204, 21, 0.44)",
  } as CSSProperties;

  const DockIcon =
    dockEdge === "left"
      ? PanelLeftClose
      : dockEdge === "top"
        ? PanelTopClose
        : PanelRightClose;

  const dockTooltip = dockEdge
    ? t("note.undockEdge", { edge: t(DOCK_EDGE_LABEL_KEY[dockEdge]) })
    : t("note.dockHint");

  const pauseTooltip = autoHidePaused
    ? t("note.resumeAutoHide")
    : t("note.pauseAutoHide");

  const hideTooltip = isMultiTab
    ? t("note.hideWindowCount", { count: tabs.length })
    : t("note.hideNote");

  const newNoteTabShortcut = formatShortcutLabel("CmdOrCtrl+T") || "Ctrl+T";
  const cheatSheetShortcut =
    formatShortcutLabel("CmdOrCtrl+Slash") || "Ctrl+/";
  const singlePlusIsTab = newNoteMode === "tab";
  const moreMenuVisualOpen = menuOpen || collapsedPopupKind === "more-menu";

  const handleSyncAlertPrimary = useCallback(
    (action: "open_account" | "retry_sync") => {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
      if (action === "open_account") {
        fireAndForget(syncBridge.openSettingsSection("account"));
      } else {
        fireAndForget(syncBridge.syncNow());
      }
    },
    [clearSyncAlertTimers, updateCollapsedPopupKind]
  );

  const handleSyncAlertDismiss = useCallback(
    (alertKey: string) => {
      clearSyncAlertTimers();
      setSyncAlertOpen(false);
      if (collapsedPopupKindRef.current === "sync-alert") {
        updateCollapsedPopupKind(null);
        fireAndForget(notePopupBridge.hide());
      }
      fireAndForget(
        syncBridge.dismissSyncAlert(alertKey).then((snap) => {
          setSyncSnapshot(snap);
        })
      );
    },
    [clearSyncAlertTimers, updateCollapsedPopupKind]
  );

  const openSyncAlert = useCallback(
    (focus: boolean) => {
      if (!syncAlert) return;
      clearSyncAlertTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        const dotEl = syncAlertDotRef.current;
        if (!dotEl) return;
        clearCollapsedOverflowCloseTimer();
        hoverIntentRef.current?.cancel();
        collapsedOverflowModeRef.current = "closed";
        collapsedOverflowHoveredRef.current = false;
        const rect = dotEl.getBoundingClientRect();
        updateCollapsedPopupKind("sync-alert");
        fireAndForget(
          notePopupBridge.show({
            kind: "sync-alert",
            anchorX: rect.left,
            anchorY: rect.top,
            anchorWidth: rect.width,
            anchorHeight: rect.height,
            align: "start",
            width: 268,
            height: 118,
            focus,
            payload: {
              color: note.meta.color,
              alert: syncAlert,
            },
          })
        );
      } else {
        const dotEl = syncAlertDotRef.current;
        if (dotEl && typeof window !== "undefined") {
          const rect = dotEl.getBoundingClientRect();
          const maxLeft = Math.max(8, window.innerWidth - 272);
          setSyncAlertPopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
        }
        setSyncAlertOpen(true);
      }
    },
    [
      clearCollapsedOverflowCloseTimer,
      clearSyncAlertTimers,
      note.meta.color,
      syncAlert,
      updateCollapsedPopupKind,
    ]
  );

  const scheduleSyncAlertClose = useCallback(() => {
    clearSyncAlertTimers();
    syncAlertCloseTimerRef.current = setTimeout(() => {
      syncAlertCloseTimerRef.current = null;
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          !syncAlertPopupHoveredRef.current &&
          collapsedPopupKindRef.current === "sync-alert"
        ) {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        }
      } else {
        setSyncAlertOpen(false);
      }
    }, 220);
  }, [clearSyncAlertTimers, updateCollapsedPopupKind]);

  const handleSyncAlertDotEnter = useCallback(() => {
    if (!syncAlert) return;
    clearSyncAlertTimers();
    syncAlertOpenTimerRef.current = setTimeout(() => {
      syncAlertOpenTimerRef.current = null;
      openSyncAlert(false);
    }, 140);
  }, [clearSyncAlertTimers, openSyncAlert, syncAlert]);

  const handleSyncAlertDotLeave = useCallback(() => {
    if (syncAlertOpenTimerRef.current) {
      clearTimeout(syncAlertOpenTimerRef.current);
      syncAlertOpenTimerRef.current = null;
    }
    scheduleSyncAlertClose();
  }, [scheduleSyncAlertClose]);

  const handleSyncAlertDotClick = useCallback(
    (e: ReactMouseEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      const suppressed = suppressPopupReopenKindRef.current;
      suppressPopupReopenKindRef.current = null;
      if (!syncAlert) return;
      clearSyncAlertTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          suppressed === "sync-alert" ||
          collapsedPopupKindRef.current === "sync-alert"
        ) {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        } else {
          openSyncAlert(true);
        }
      } else {
        setSyncAlertOpen((v) => {
          if (!v && syncAlertDotRef.current && typeof window !== "undefined") {
            const rect = syncAlertDotRef.current.getBoundingClientRect();
            const maxLeft = Math.max(8, window.innerWidth - 272);
            setSyncAlertPopoverLeft(Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft)));
          }
          return !v;
        });
      }
    },
    [clearSyncAlertTimers, openSyncAlert, syncAlert, updateCollapsedPopupKind]
  );

  const handleWelcomeGuideLogin = useCallback(() => {
    clearWelcomeGuideTimers();
    setWelcomeGuideOpen(false);
    if (collapsedPopupKindRef.current === "welcome-guide") {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    fireAndForget(syncBridge.openSettingsSection("account"));
  }, [clearWelcomeGuideTimers, updateCollapsedPopupKind]);

  const handleWelcomeGuideDismiss = useCallback(() => {
    clearWelcomeGuideTimers();
    setWelcomeGuideOpen(false);
    setWelcomeCloudGuideDismissed(true);
    if (collapsedPopupKindRef.current === "welcome-guide") {
      updateCollapsedPopupKind(null);
      fireAndForget(notePopupBridge.hide());
    }
    fireAndForget(
      settingsBridge.dismissWelcomeCloudGuide().then((snap) => {
        if (typeof snap?.welcomeCloudGuideDismissed === "boolean") {
          setWelcomeCloudGuideDismissed(snap.welcomeCloudGuideDismissed);
        }
      })
    );
  }, [clearWelcomeGuideTimers, updateCollapsedPopupKind]);

  const openWelcomeGuide = useCallback(
    (focus: boolean) => {
      if (!showWelcomeGuide) return;
      clearWelcomeGuideTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        const dotEl = welcomeGuideDotRef.current;
        if (!dotEl) return;
        clearCollapsedOverflowCloseTimer();
        hoverIntentRef.current?.cancel();
        collapsedOverflowModeRef.current = "closed";
        collapsedOverflowHoveredRef.current = false;
        const rect = dotEl.getBoundingClientRect();
        updateCollapsedPopupKind("welcome-guide");
        fireAndForget(
          notePopupBridge.show({
            kind: "welcome-guide",
            anchorX: rect.left,
            anchorY: rect.top,
            anchorWidth: rect.width,
            anchorHeight: rect.height,
            align: "start",
            width: 268,
            height: 118,
            focus,
            payload: {
              color: note.meta.color,
            },
          })
        );
      } else {
        const dotEl = welcomeGuideDotRef.current;
        if (dotEl && typeof window !== "undefined") {
          const rect = dotEl.getBoundingClientRect();
          const maxLeft = Math.max(8, window.innerWidth - 272);
          setWelcomeGuidePopoverLeft(
            Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft))
          );
        }
        setWelcomeGuideOpen(true);
      }
    },
    [
      clearCollapsedOverflowCloseTimer,
      clearWelcomeGuideTimers,
      note.meta.color,
      showWelcomeGuide,
      updateCollapsedPopupKind,
    ]
  );

  const scheduleWelcomeGuideClose = useCallback(() => {
    clearWelcomeGuideTimers();
    welcomeGuideCloseTimerRef.current = setTimeout(() => {
      welcomeGuideCloseTimerRef.current = null;
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          !welcomeGuidePopupHoveredRef.current &&
          collapsedPopupKindRef.current === "welcome-guide"
        ) {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        }
      } else {
        setWelcomeGuideOpen(false);
      }
    }, 220);
  }, [clearWelcomeGuideTimers, updateCollapsedPopupKind]);

  const handleWelcomeGuideDotEnter = useCallback(() => {
    if (!showWelcomeGuide) return;
    clearWelcomeGuideTimers();
    welcomeGuideOpenTimerRef.current = setTimeout(() => {
      welcomeGuideOpenTimerRef.current = null;
      openWelcomeGuide(false);
    }, 160);
  }, [clearWelcomeGuideTimers, openWelcomeGuide, showWelcomeGuide]);

  const handleWelcomeGuideDotLeave = useCallback(() => {
    if (welcomeGuideOpenTimerRef.current) {
      clearTimeout(welcomeGuideOpenTimerRef.current);
      welcomeGuideOpenTimerRef.current = null;
    }
    scheduleWelcomeGuideClose();
  }, [scheduleWelcomeGuideClose]);

  const handleWelcomeGuideDotClick = useCallback(
    (e: ReactMouseEvent<HTMLButtonElement>) => {
      e.stopPropagation();
      const suppressed = suppressPopupReopenKindRef.current;
      suppressPopupReopenKindRef.current = null;
      if (!showWelcomeGuide) return;
      clearWelcomeGuideTimers();
      if (collapsedRef.current && isTauriRuntime()) {
        if (
          suppressed === "welcome-guide" ||
          collapsedPopupKindRef.current === "welcome-guide"
        ) {
          updateCollapsedPopupKind(null);
          fireAndForget(notePopupBridge.hide());
        } else {
          openWelcomeGuide(true);
        }
      } else {
        setWelcomeGuideOpen((v) => {
          if (!v && welcomeGuideDotRef.current && typeof window !== "undefined") {
            const rect = welcomeGuideDotRef.current.getBoundingClientRect();
            const maxLeft = Math.max(8, window.innerWidth - 272);
            setWelcomeGuidePopoverLeft(
              Math.round(Math.min(Math.max(8, rect.left - 4), maxLeft))
            );
          }
          return !v;
        });
      }
    },
    [
      clearWelcomeGuideTimers,
      openWelcomeGuide,
      showWelcomeGuide,
      updateCollapsedPopupKind,
    ]
  );

  popupActionHandlersRef.current = (action: NotePopupAction) => {
    switch (action.type) {
      case "change-color":
        void handleColorChange(action.color);
        break;
      case "rename":
        setMenuOpen(false);
        resetDeleteConfirm();
        beginTitleEdit();
        break;
      case "new-tab":
        void handleCreateTab();
        break;
      case "toggle-collapse":
        void handleToggleCollapse();
        break;
      case "detach-tab":
        void handleDetachTab(action.noteId);
        break;
      case "merge-all":
        void handleMergeAll();
        break;
      case "open-cheatsheet":
        setMenuOpen(false);
        resetDeleteConfirm();
        fireAndForget(cheatsheetBridge.openWindow());
        break;
      case "open-settings":
        setMenuOpen(false);
        resetDeleteConfirm();
        fireAndForget(settingsBridge.openWindow());
        break;
      case "delete-note": {
        deletingRef.current = true;
        contentSaver.discardNote(action.noteId);
        resetDeleteConfirm();
        setMenuOpen(false);
        closeOverflow(false);
        void noteBridge
          .deleteNote(action.noteId)
          .then(() => {
            void refreshNoteTitles();
          })
          .catch((error) => {
            deletingRef.current = false;
            showTitleError(getErrorMessage(error));
          });
        break;
      }
      case "switch-tab":
        void handleSwitchTab(action.noteId);
        break;
      case "close-tab":
        void handleCloseTab(action.noteId);
        break;
      case "sync-alert-primary":
        handleSyncAlertPrimary(action.action);
        break;
      case "sync-alert-dismiss":
        handleSyncAlertDismiss(action.alertKey);
        break;
      case "welcome-guide-login":
        handleWelcomeGuideLogin();
        break;
      case "welcome-guide-dismiss":
        handleWelcomeGuideDismiss();
        break;
      case "popup-hover-enter":
        if (collapsedPopupKindRef.current === "overflow-tabs") {
          collapsedOverflowHoveredRef.current = true;
          clearCollapsedOverflowCloseTimer();
        } else if (collapsedPopupKindRef.current === "sync-alert") {
          syncAlertPopupHoveredRef.current = true;
          clearSyncAlertTimers();
        } else if (collapsedPopupKindRef.current === "welcome-guide") {
          welcomeGuidePopupHoveredRef.current = true;
          clearWelcomeGuideTimers();
        }
        break;
      case "popup-hover-leave":
        if (collapsedPopupKindRef.current === "overflow-tabs") {
          collapsedOverflowHoveredRef.current = false;
          scheduleCollapsedOverflowClose(200);
        } else if (collapsedPopupKindRef.current === "sync-alert") {
          syncAlertPopupHoveredRef.current = false;
          scheduleSyncAlertClose();
        } else if (collapsedPopupKindRef.current === "welcome-guide") {
          welcomeGuidePopupHoveredRef.current = false;
          scheduleWelcomeGuideClose();
        }
        break;
    }
  };

  const redAlertDotRing = theme.isDark
    ? "0 0 0 1.5px rgba(38, 40, 44, 0.88), 0 0 0 2.5px rgba(239, 68, 68, 0.34)"
    : "0 0 0 1.5px rgba(255, 255, 255, 0.85), 0 0 0 2.5px rgba(239, 68, 68, 0.25)";
  const warmGuideDotRing = theme.isDark
    ? "0 0 0 1.5px rgba(38, 40, 44, 0.85), 0 0 0 3px rgba(232, 132, 78, 0.30)"
    : "0 0 0 1.5px rgba(255, 255, 255, 0.88), 0 0 0 3px rgba(232, 132, 78, 0.24)";

  const headerStyle: CSSProperties = {
    backgroundColor: mergePreview?.active
      ? `color-mix(in srgb, ${theme.accent} 14%, ${theme.headerBg})`
      : theme.headerBg,
    borderBottom:
      isMultiTab || collapsed ? "none" : `1px solid ${theme.border}`,
    boxShadow: mergePreview?.active
      ? `inset 0 0 0 2px ${theme.accent}`
      : undefined,
  };

  const actionBtnSizeClass = isMultiTab ? "h-6 w-6" : "h-7 w-7";
  const actionBtnRevealOpenClass = isMultiTab
    ? "w-6 opacity-100"
    : "w-7 opacity-100";
  const actionBtnRevealClosedClass = isMultiTab
    ? "w-0 opacity-0 group-hover/win:w-6 group-hover/win:opacity-100"
    : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100";

  return (
    <div
      ref={windowRootRef}
      data-window-label={effectiveWindowLabel}
      data-group-id={groupId ?? undefined}
      className={`group/win relative flex h-full w-full flex-col overflow-hidden select-none ${
        win10Frame ? "rounded-[10px]" : ""
      }`}
      style={themeVars}
    >
      <style>{`@keyframes daynote-title-error-in {
        0% { opacity: 0; transform: translateY(-4px); }
        100% { opacity: 1; transform: translateY(0); }
      }
      @keyframes daynote-guide-pulse {
        0%, 100% { transform: scale(1); opacity: 0.92; }
        50% { transform: scale(1.12); opacity: 1; }
      }`}</style>

      {/* Frameless drag header (double-click blank area to collapse/expand) */}
      <header
        ref={headerRef}
        data-tauri-drag-region
        onDoubleClick={(e) => {
          if (
            (e.target as HTMLElement).closest(
              "button, input, [data-top-tab-id]"
            )
          ) {
            return;
          }
          void handleToggleCollapse();
        }}
        className={`relative flex h-10 shrink-0 items-center justify-between transition-colors ${
          isMultiTab
            ? `dn-tab-header pl-1.5 pr-1.5 ${collapsed ? "is-collapsed" : ""}`
            : "px-2"
        }`}
        style={headerStyle}
      >
        {isMultiTab ? (
          <div
            data-tauri-drag-region
            role="tablist"
            aria-label={t("note.tabsAria")}
            className="flex min-w-0 flex-1 items-end gap-1 self-stretch overflow-x-clip pl-1.5 pr-1"
          >
            {topTabs.map((item) => {
              const { tab, isActive, slotNumber, width, minWidth } = item;
              const tabTheme = NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow;
              const isDraggingThis =
                tabDrag?.started && tabDrag.draggedId === tab.id;
              const showDropIndicator =
                tabDrag?.started &&
                !tabDrag.detachReady &&
                tabDrag.dropTargetId === tab.id &&
                tabDrag.dropSide !== null;

              return (
                <div
                  key={tab.id}
                  role="tab"
                  tabIndex={isActive ? 0 : -1}
                  aria-selected={isActive}
                  data-top-tab-id={tab.id}
                  onPointerDown={(e) => handleTabPointerDown(e, tab.id)}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    if (isActive && !editingTitle) {
                      beginTitleEdit();
                    }
                  }}
                  className={`group/tab relative mt-[5px] flex h-[35px] cursor-default items-center gap-[5px] self-end pl-[9px] pr-[5px] pb-[2px] text-xs transition-colors ${
                    isActive
                      ? "dn-tab-active font-semibold"
                      : `rounded-t-[7px] font-normal ${
                          theme.isDark
                            ? "hover:bg-white/[0.09]"
                            : "hover:bg-black/[0.055]"
                        }`
                  }`}
                  style={{
                    color: isActive ? theme.text : theme.muted,
                    opacity: isDraggingThis ? 0.45 : undefined,
                    width: `${width}px`,
                    flex: `0 1 ${width}px`,
                    minWidth: `${Math.min(width, minWidth)}px`,
                  }}
                >
                  {showDropIndicator && (
                    <span
                      aria-hidden="true"
                      className="pointer-events-none absolute top-1 bottom-1 z-10 w-[2px] rounded-full"
                      style={{
                        backgroundColor: theme.accent,
                        left: tabDrag.dropSide === "before" ? "-3px" : undefined,
                        right: tabDrag.dropSide === "after" ? "-3px" : undefined,
                      }}
                    />
                  )}

                  <div className="flex min-w-0 flex-1 items-center gap-[5px] overflow-hidden">
                    {isActive && syncAlert ? (
                      <button
                        ref={syncAlertDotRef}
                        type="button"
                        aria-label={t("note.syncAlert.aria")}
                        onPointerDown={(e) => {
                          e.stopPropagation();
                          suppressPopupReopenKindRef.current =
                            collapsedRef.current &&
                            isTauriRuntime() &&
                            collapsedPopupKindRef.current === "sync-alert"
                              ? "sync-alert"
                              : null;
                        }}
                        onDoubleClick={(e) => e.stopPropagation()}
                        onMouseEnter={handleSyncAlertDotEnter}
                        onMouseLeave={handleSyncAlertDotLeave}
                        onClick={handleSyncAlertDotClick}
                        className="grid h-4 w-4 shrink-0 place-items-center rounded-full transition hover:scale-110"
                      >
                        <span
                          className="h-2 w-2 rounded-full"
                          style={{
                            backgroundColor: "#EF4444",
                            boxShadow: redAlertDotRing,
                          }}
                        />
                      </button>
                    ) : isActive && showWelcomeGuide ? (
                      <button
                        ref={welcomeGuideDotRef}
                        type="button"
                        aria-label={t("note.welcomeGuide.aria")}
                        onPointerDown={(e) => {
                          e.stopPropagation();
                          suppressPopupReopenKindRef.current =
                            collapsedRef.current &&
                            isTauriRuntime() &&
                            collapsedPopupKindRef.current === "welcome-guide"
                              ? "welcome-guide"
                              : null;
                        }}
                        onDoubleClick={(e) => e.stopPropagation()}
                        onMouseEnter={handleWelcomeGuideDotEnter}
                        onMouseLeave={handleWelcomeGuideDotLeave}
                        onClick={handleWelcomeGuideDotClick}
                        className="grid h-4 w-4 shrink-0 place-items-center rounded-full transition hover:scale-110"
                      >
                        <span
                          className="h-2 w-2 rounded-full"
                          style={{
                            backgroundColor: "#E8844E",
                            boxShadow: warmGuideDotRing,
                            animation: "daynote-guide-pulse 2.8s ease-in-out infinite",
                          }}
                        />
                      </button>
                    ) : isActive && normalSyncTooltip ? (
                      <Tooltip
                        content={normalSyncTooltip}
                        align="start"
                        disabled={Boolean(tabDrag?.started)}
                      >
                        <span
                          className="h-2 w-2 shrink-0 rounded-full"
                          style={{
                            backgroundColor: tabTheme.swatch,
                            boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                          }}
                        />
                      </Tooltip>
                    ) : (
                      <span
                        className="h-2 w-2 shrink-0 rounded-full"
                        style={{
                          backgroundColor: tabTheme.swatch,
                          boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                        }}
                      />
                    )}

                    {isActive && editingTitle ? (
                      <input
                        ref={titleInputRef}
                        type="text"
                        value={titleDraft}
                        onChange={(e) => {
                          lastTypingAtRef.current = Date.now();
                          setTitleDraft(e.target.value);
                        }}
                        onBlur={() => void commitTitleEdit()}
                        onKeyDown={handleTitleKeyDown}
                        onPointerDown={(e) => e.stopPropagation()}
                        onMouseDown={(e) => e.stopPropagation()}
                        onDoubleClick={(e) => e.stopPropagation()}
                        aria-label={t("note.titleAria")}
                        className="h-5 min-w-0 flex-1 rounded border px-1 text-xs font-medium outline-none"
                        style={{
                          backgroundColor: theme.isDark
                            ? "rgba(255, 255, 255, 0.12)"
                            : "rgba(255, 255, 255, 0.72)",
                          borderColor: theme.accent,
                          color: theme.text,
                        }}
                      />
                    ) : (
                      <Tooltip
                        content={tab.title}
                        side="bottom"
                        delayMs={320}
                        disabled={editingTitle || Boolean(tabDrag?.started)}
                        shortcut={
                          slotNumber <= 9
                            ? formatShortcutLabel(`CmdOrCtrl+${slotNumber}`)
                            : undefined
                        }
                        shrinkable
                        canOpen={() => {
                          const el = titleSpanRefs.current.get(tab.id);
                          return Boolean(
                            el && el.scrollWidth > el.clientWidth + 1
                          );
                        }}
                      >
                        <span
                          ref={(el) => {
                            if (el) {
                              titleSpanRefs.current.set(tab.id, el);
                            } else {
                              titleSpanRefs.current.delete(tab.id);
                            }
                          }}
                          className="min-w-0 flex-1 truncate"
                        >
                          {tab.title}
                        </span>
                      </Tooltip>
                    )}

                    {!(isActive && editingTitle) && (
                      <Tooltip
                        content={t("note.hideThisNote")}
                        shortcut={
                          isActive
                            ? formatShortcutLabel("CmdOrCtrl+W") || "Ctrl+W"
                            : undefined
                        }
                      >
                        <button
                          type="button"
                          aria-label={t("note.hideTabAria", { title: tab.title })}
                          data-tab-close="true"
                          onPointerDown={(e) => e.stopPropagation()}
                          onDoubleClick={(e) => e.stopPropagation()}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleCloseTab(tab.id);
                          }}
                          className={`grid h-[18px] shrink-0 place-items-center overflow-hidden rounded-[5px] transition-all duration-120 ${
                            isActive
                              ? "w-[18px] opacity-55 hover:opacity-100"
                              : "w-0 opacity-0 group-hover/tab:w-[18px] group-hover/tab:opacity-55 hover:!opacity-100"
                          } ${btnHoverClass}`}
                        >
                          <X className="h-[11px] w-[11px] stroke-[2.2]" />
                        </button>
                      </Tooltip>
                    )}
                  </div>
                </div>
              );
            })}

            {overflowTabs.length > 0 && (() => {
              const overflowVisualOpen =
                overflowOpen || collapsedPopupKind === "overflow-tabs";
              return (
                <button
                  ref={overflowButtonRef}
                  type="button"
                  aria-label={t("note.moreTabsCount", { count: tabs.length })}
                  aria-expanded={overflowVisualOpen}
                  onPointerDown={(e) => {
                    e.stopPropagation();
                    suppressPopupReopenKindRef.current =
                      collapsedRef.current &&
                      isTauriRuntime() &&
                      collapsedPopupKindRef.current === "overflow-tabs" &&
                      collapsedOverflowModeRef.current === "pinned"
                        ? "overflow-tabs"
                        : null;
                  }}
                  onDoubleClick={(e) => e.stopPropagation()}
                  onPointerEnter={handleOverflowPointerEnter}
                  onPointerMove={handleOverflowPointerMove}
                  onPointerLeave={handleOverflowPointerLeave}
                  onClick={handleOverflowButtonClick}
                  className={`inline-flex h-6 shrink-0 items-center gap-[3px] self-center rounded-[7px] pl-[7px] pr-[6px] font-mono text-[11px] font-semibold transition-colors ${
                    overflowVisualOpen
                      ? ""
                      : theme.isDark
                        ? "bg-white/[0.09] hover:bg-white/[0.15]"
                        : "bg-black/[0.055] hover:bg-black/[0.09]"
                  }`}
                  style={{
                    backgroundColor: overflowVisualOpen
                      ? activeBtnBg
                      : undefined,
                    color: overflowVisualOpen ? theme.text : theme.muted,
                  }}
                >
                  <span>+{overflowTabs.length}</span>
                  <ChevronDown className="h-3 w-3 stroke-[2.2]" />
                </button>
              );
            })()}

            {overflowTabs.length === 0 && (
              <Tooltip
                content={t("note.newTab")}
                shortcut={newNoteTabShortcut}
                wrapperClassName="self-center"
              >
                <button
                  type="button"
                  aria-label={t("note.newTab")}
                  onPointerDown={(e) => e.stopPropagation()}
                  onDoubleClick={(e) => e.stopPropagation()}
                  onClick={() => void handleCreateTab()}
                  className={`flex h-6 w-6 shrink-0 items-center justify-center self-center rounded-[7px] opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                >
                  <Plus className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            )}

            <div
              data-tauri-drag-region
              className="min-w-[6px] flex-1 self-stretch"
            />
          </div>
        ) : (
          <div
            data-tauri-drag-region
            className="flex min-w-0 flex-1 items-center gap-1 pr-2"
          >
            <Tooltip
              content={singlePlusIsTab ? t("note.newTab") : t("note.newNote")}
              shortcut={
                singlePlusIsTab
                  ? newNoteTabShortcut
                  : formatShortcutLabel(shortcuts.newNote)
              }
              align="start"
            >
              <button
                type="button"
                aria-label={singlePlusIsTab ? t("note.newTab") : t("note.newNote")}
                onClick={() => void handleNewNote()}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition ${btnHoverClass}`}
              >
                <Plus className="h-4 w-4" />
              </button>
            </Tooltip>

            {!isMultiTab && syncAlert && (
              <button
                ref={syncAlertDotRef}
                type="button"
                aria-label={t("note.syncAlert.aria")}
                onPointerDown={(e) => {
                  e.stopPropagation();
                  suppressPopupReopenKindRef.current =
                    collapsedRef.current &&
                    isTauriRuntime() &&
                    collapsedPopupKindRef.current === "sync-alert"
                      ? "sync-alert"
                      : null;
                }}
                onMouseDown={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
                onMouseEnter={handleSyncAlertDotEnter}
                onMouseLeave={handleSyncAlertDotLeave}
                onClick={handleSyncAlertDotClick}
                className="grid h-5 w-5 shrink-0 place-items-center rounded-full transition hover:scale-110"
              >
                <span
                  className="h-2 w-2 rounded-full"
                  style={{
                    backgroundColor: "#EF4444",
                    boxShadow: redAlertDotRing,
                  }}
                />
              </button>
            )}

            {!isMultiTab && !syncAlert && showWelcomeGuide && (
              <button
                ref={welcomeGuideDotRef}
                type="button"
                aria-label={t("note.welcomeGuide.aria")}
                onPointerDown={(e) => {
                  e.stopPropagation();
                  suppressPopupReopenKindRef.current =
                    collapsedRef.current &&
                    isTauriRuntime() &&
                    collapsedPopupKindRef.current === "welcome-guide"
                      ? "welcome-guide"
                      : null;
                }}
                onMouseDown={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
                onMouseEnter={handleWelcomeGuideDotEnter}
                onMouseLeave={handleWelcomeGuideDotLeave}
                onClick={handleWelcomeGuideDotClick}
                className="grid h-5 w-5 shrink-0 place-items-center rounded-full transition hover:scale-110"
              >
                <span
                  className="h-2 w-2 rounded-full"
                  style={{
                    backgroundColor: "#E8844E",
                    boxShadow: warmGuideDotRing,
                    animation: "daynote-guide-pulse 2.8s ease-in-out infinite",
                  }}
                />
              </button>
            )}

            {editingTitle ? (
              <input
                ref={titleInputRef}
                type="text"
                value={titleDraft}
                onChange={(e) => {
                  lastTypingAtRef.current = Date.now();
                  setTitleDraft(e.target.value);
                }}
                onBlur={() => void commitTitleEdit()}
                onKeyDown={handleTitleKeyDown}
                onMouseDown={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
                aria-label={t("note.titleAria")}
                className="h-6 min-w-0 max-w-[180px] flex-1 rounded-md border px-1.5 text-xs font-medium outline-none"
                style={{
                  backgroundColor: theme.isDark
                    ? "rgba(255, 255, 255, 0.12)"
                    : "rgba(255, 255, 255, 0.62)",
                  borderColor: theme.accent,
                  color: theme.text,
                }}
              />
            ) : (
              <div
                data-tauri-drag-region
                className="flex min-w-0 flex-1 items-center [&>span]:min-w-0 [&>span]:max-w-full [&>span]:shrink"
              >
                <Tooltip
                  content={t("note.doubleClickRename")}
                  shortcut="F2"
                  align="start"
                  disabled={editingTitle}
                >
                  <button
                    type="button"
                    aria-label={t("note.doubleClickRename")}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      beginTitleEdit();
                    }}
                    onMouseDown={handleTitleMouseDown}
                    className={`inline-flex max-w-full min-w-0 cursor-default items-center rounded-md px-1.5 py-0.5 text-left text-xs font-medium transition ${
                      theme.isDark ? "hover:bg-white/12" : "hover:bg-black/8"
                    }`}
                    style={{ color: theme.text }}
                  >
                    <span className="block truncate text-xs font-medium">
                      {note.meta.title}
                    </span>
                  </button>
                </Tooltip>
              </div>
            )}
          </div>
        )}

        <div
          ref={actionsRef}
          className={`relative flex shrink-0 items-center ${isMultiTab ? "gap-0" : "gap-0.5"}`}
        >
          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              dockEdge !== null || moreMenuVisualOpen
                ? actionBtnRevealOpenClass
                : actionBtnRevealClosedClass
            }`}
          >
            <Tooltip content={dockTooltip}>
              <button
                type="button"
                aria-label={dockTooltip}
                onClick={() => void handleToggleDock()}
                className={`flex ${actionBtnSizeClass} shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  opacity: dockEdge ? 1 : undefined,
                }}
              >
                <DockIcon className="h-3.5 w-3.5" />
              </button>
            </Tooltip>
          </div>

          {dockEdge !== null && (
            <Tooltip content={pauseTooltip}>
              <button
                type="button"
                aria-label={pauseTooltip}
                onClick={() => void handleToggleAutoHidePause()}
                className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-80 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  opacity: autoHidePaused ? 1 : undefined,
                }}
              >
                {autoHidePaused ? (
                  <Lock className="h-3.5 w-3.5" />
                ) : (
                  <LockOpen className="h-3.5 w-3.5" />
                )}
              </button>
            </Tooltip>
          )}

          <div
            className={`flex items-center overflow-hidden transition-all duration-150 ${
              pinned || moreMenuVisualOpen
                ? actionBtnRevealOpenClass
                : actionBtnRevealClosedClass
            }`}
          >
            <Tooltip content={pinned ? t("common.unpinWindow") : t("common.pinWindow")}>
              <button
                type="button"
                aria-label={pinned ? t("common.unpinWindow") : t("common.pinWindow")}
                onClick={() => void handleTogglePin()}
                className={`flex ${actionBtnSizeClass} shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                style={{
                  opacity: pinned ? 1 : undefined,
                }}
              >
                <Pin
                  className="h-3.5 w-3.5"
                  style={{
                    transform: pinned ? "rotate(0deg)" : "rotate(45deg)",
                  }}
                />
              </button>
            </Tooltip>
          </div>

          {!isMultiTab && (
            <div
              className={`flex items-center overflow-hidden transition-all duration-150 ${
                collapsed || moreMenuVisualOpen
                  ? "w-7 opacity-100"
                  : "w-0 opacity-0 group-hover/win:w-7 group-hover/win:opacity-100"
              }`}
            >
              <Tooltip content={collapsed ? t("note.expandNote") : t("note.collapseNote")}>
                <button
                  type="button"
                  aria-label={collapsed ? t("note.expandNote") : t("note.collapseNote")}
                  onClick={() => void handleToggleCollapse()}
                  className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
                >
                  {collapsed ? (
                    <ChevronDown className="h-4 w-4" />
                  ) : (
                    <ChevronUp className="h-4 w-4" />
                  )}
                </button>
              </Tooltip>
            </div>
          )}

          <Tooltip content={t("note.moreOptions")} disabled={moreMenuVisualOpen}>
            <button
              ref={moreButtonRef}
              type="button"
              aria-label={t("note.moreOptions")}
              onPointerDown={() => {
                suppressPopupReopenKindRef.current =
                  collapsedRef.current &&
                  isTauriRuntime() &&
                  collapsedPopupKindRef.current === "more-menu"
                    ? "more-menu"
                    : null;
              }}
              onClick={() => {
                const suppressed = suppressPopupReopenKindRef.current;
                suppressPopupReopenKindRef.current = null;
                closeOverflow(false);
                clearCollapsedOverflowCloseTimer();
                collapsedOverflowModeRef.current = "closed";
                collapsedOverflowHoveredRef.current = false;
                setSyncAlertOpen(false);
                setWelcomeGuideOpen(false);
                if (collapsed && isTauriRuntime()) {
                  if (
                    suppressed === "more-menu" ||
                    collapsedPopupKindRef.current === "more-menu"
                  ) {
                    updateCollapsedPopupKind(null);
                    fireAndForget(notePopupBridge.hide());
                  } else {
                    const btnEl = moreButtonRef.current;
                    if (btnEl) {
                      const rect = btnEl.getBoundingClientRect();
                      const estHeight = isMultiTab ? 314 : 258;
                      updateCollapsedPopupKind("more-menu");
                      fireAndForget(
                        notePopupBridge.show({
                          kind: "more-menu",
                          anchorX: rect.left,
                          anchorY: rect.top,
                          anchorWidth: rect.width,
                          anchorHeight: rect.height,
                          align: "end",
                          width: 214,
                          height: estHeight,
                          focus: true,
                          payload: {
                            noteId: note.meta.id,
                            color: note.meta.color,
                            isMultiTab,
                            collapsed: true,
                            newNoteTabShortcut,
                            cheatSheetShortcut,
                          },
                        })
                      );
                    }
                  }
                  return;
                }
                if (menuOpen) {
                  setMenuOpen(false);
                  resetDeleteConfirm();
                } else {
                  setMenuOpen(true);
                }
              }}
              className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
              style={{
                opacity: moreMenuVisualOpen ? 1 : undefined,
              }}
            >
              <MoreHorizontal className="h-3.5 w-3.5" />
            </button>
          </Tooltip>

          <Tooltip content={hideTooltip} align="end">
            <button
              type="button"
              aria-label={hideTooltip}
              onClick={handleHideWindow}
              className={`flex ${actionBtnSizeClass} items-center justify-center rounded-md opacity-75 transition hover:opacity-100 ${btnHoverClass}`}
            >
              <X className="h-4 w-4" />
            </button>
          </Tooltip>

          {/* More options popover (expanded state; collapsed state uses external note-popup window) */}
          {menuOpen && !collapsed && (
              <div
                ref={menuPopoverRef}
                onDoubleClick={(e) => e.stopPropagation()}
                className="dn-popover-in absolute right-0 top-9 z-30 w-[214px] rounded-xl p-2 shadow-xl"
                style={{
                  backgroundColor: theme.bg,
                  border: `1px solid ${theme.border}`,
                  color: theme.text,
                }}
              >
                <div
                  className="px-1 pb-1.5 text-[10px] font-medium"
                  style={{ color: theme.muted }}
                >
                  {t("note.themeColor")}
                </div>
                <div className="flex items-center justify-between gap-1 px-1 pb-2">
                  {NOTE_COLORS.map((color) => (
                    <Tooltip
                      key={color}
                      content={getNoteColorLabel(color, locale)}
                      side="top"
                    >
                      <button
                        type="button"
                        aria-label={getNoteColorLabel(color, locale)}
                        onClick={() => void handleColorChange(color)}
                        className="h-5 w-5 rounded-full transition hover:scale-110"
                        style={{
                          backgroundColor: NOTE_THEMES[color].swatch,
                          outline:
                            color === note.meta.color
                              ? `2px solid ${theme.text}`
                              : "none",
                          outlineOffset: "1px",
                        }}
                      />
                    </Tooltip>
                  ))}
                </div>
                <div
                  className="my-1 h-px"
                  style={{ backgroundColor: theme.border }}
                />
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    resetDeleteConfirm();
                    beginTitleEdit();
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <Pencil className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">{t("note.rename")}</span>
                  </span>
                  <kbd
                    className="shrink-0 font-mono text-[10px]"
                    style={{ color: theme.muted }}
                  >
                    F2
                  </kbd>
                </button>
                <button
                  type="button"
                  onClick={() => void handleCreateTab()}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <SquarePlus className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">{t("note.newTab")}</span>
                  </span>
                  <kbd
                    className="shrink-0 font-mono text-[10px]"
                    style={{ color: theme.muted }}
                  >
                    {newNoteTabShortcut}
                  </kbd>
                </button>
                {isMultiTab && (
                  <>
                    <button
                      type="button"
                      onClick={() => void handleToggleCollapse()}
                      className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                        theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                      }`}
                      style={{ color: theme.text }}
                    >
                      {collapsed ? (
                        <ChevronDown className="h-3.5 w-3.5 shrink-0" />
                      ) : (
                        <ChevronUp className="h-3.5 w-3.5 shrink-0" />
                      )}
                      <span className="truncate">
                        {collapsed ? t("note.expandNote") : t("note.collapseNote")}
                      </span>
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleDetachTab(note.meta.id)}
                      className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                        theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                      }`}
                      style={{ color: theme.text }}
                    >
                      <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                      <span className="truncate">{t("note.detachToWindow")}</span>
                    </button>
                  </>
                )}
                <button
                  type="button"
                  onClick={() => void handleMergeAll()}
                  className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <Merge className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">{t("note.mergeAllNotes")}</span>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    resetDeleteConfirm();
                    fireAndForget(cheatsheetBridge.openWindow());
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <BookOpen className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">{t("note.openCheatSheet")}</span>
                  </span>
                  <kbd
                    className="shrink-0 font-mono text-[10px]"
                    style={{ color: theme.muted }}
                  >
                    {formatShortcutLabel("CmdOrCtrl+Slash") || "Ctrl+/"}
                  </kbd>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    resetDeleteConfirm();
                    fireAndForget(settingsBridge.openWindow());
                  }}
                  className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                  }`}
                  style={{ color: theme.text }}
                >
                  <Settings className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">{t("note.openSettings")}</span>
                </button>
                <div
                  className="my-1 h-px"
                  style={{ backgroundColor: theme.border }}
                />
                <button
                  type="button"
                  onClick={() => void handleDelete()}
                  className={`flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium transition ${
                    confirmDelete
                      ? "bg-red-500/15 text-red-500 hover:bg-red-500/20"
                      : theme.isDark
                        ? "hover:bg-white/10"
                        : "hover:bg-black/8"
                  }`}
                  style={{
                    color: confirmDelete ? "#EF4444" : theme.text,
                  }}
                >
                  <Trash2 className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">
                    {confirmDelete ? t("note.confirmDeleteAgain") : t("note.deleteNote")}
                  </span>
                </button>
              </div>
            )}
        </div>

        {/* Interactive sync alert popover (expanded state; collapsed state uses external note-popup window) */}
        {syncAlertOpen && syncAlert && !collapsed && (
          <div
            ref={syncAlertPopoverRef}
            onMouseEnter={clearSyncAlertTimers}
            onMouseLeave={scheduleSyncAlertClose}
            onMouseDown={(e) => e.stopPropagation()}
            onDoubleClick={(e) => e.stopPropagation()}
            className="dn-popover-in absolute top-10 z-40 w-[264px] max-w-[calc(100vw-16px)] rounded-xl p-2.5 shadow-xl"
            style={{
              left: `${syncAlertPopoverLeft}px`,
              backgroundColor: theme.bg,
              border: `1px solid ${theme.border}`,
              color: theme.text,
            }}
          >
            <div className="flex items-start justify-between gap-2">
              <div className="flex min-w-0 items-start gap-1.5">
                <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#EF4444]" />
                <div className="min-w-0">
                  <div className="text-[12px] font-semibold leading-tight">
                    {syncAlert.title}
                  </div>
                  <p
                    className="mt-1 line-clamp-3 text-[11px] leading-snug"
                    style={{ color: theme.muted }}
                  >
                    {syncAlert.description}
                  </p>
                </div>
              </div>
              <Tooltip content={t("note.syncAlert.dismiss")} align="end">
                <button
                  type="button"
                  aria-label={t("note.syncAlert.dismiss")}
                  onClick={() => handleSyncAlertDismiss(syncAlert.alertKey)}
                  className={`grid h-5 w-5 shrink-0 place-items-center rounded-md transition ${btnHoverClass}`}
                  style={{ color: theme.muted }}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            <div className="mt-2 flex items-center justify-between gap-2 pt-0.5">
              <button
                type="button"
                onClick={() => handleSyncAlertPrimary(syncAlert.primaryAction)}
                className="inline-flex h-6 items-center justify-center rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
              >
                {syncAlert.primaryActionLabel}
              </button>
              <button
                type="button"
                onClick={() => handleSyncAlertDismiss(syncAlert.alertKey)}
                className={`inline-flex h-6 items-center justify-center rounded-md px-2 text-[11px] font-medium transition ${btnHoverClass}`}
                style={{ color: theme.muted }}
              >
                {t("note.syncAlert.dismiss")}
              </button>
            </div>
          </div>
        )}

        {/* Interactive welcome cloud guide popover (expanded state; collapsed state uses external note-popup window) */}
        {welcomeGuideOpen && showWelcomeGuide && !collapsed && (
          <div
            ref={welcomeGuidePopoverRef}
            onMouseEnter={clearWelcomeGuideTimers}
            onMouseLeave={scheduleWelcomeGuideClose}
            onMouseDown={(e) => e.stopPropagation()}
            onDoubleClick={(e) => e.stopPropagation()}
            className="dn-popover-in absolute top-10 z-40 w-[264px] max-w-[calc(100vw-16px)] rounded-xl p-2.5 shadow-xl"
            style={{
              left: `${welcomeGuidePopoverLeft}px`,
              backgroundColor: theme.bg,
              border: `1px solid ${theme.border}`,
              color: theme.text,
            }}
          >
            <div className="flex items-start justify-between gap-2">
              <div className="flex min-w-0 items-start gap-1.5">
                <Sparkles className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#E8844E]" />
                <div className="min-w-0">
                  <div className="text-[12px] font-semibold leading-tight">
                    {t("note.welcomeGuide.title")}
                  </div>
                  <p
                    className="mt-1 line-clamp-3 text-[11px] leading-snug"
                    style={{ color: theme.muted }}
                  >
                    {t("note.welcomeGuide.desc")}
                  </p>
                </div>
              </div>
              <Tooltip content={t("note.welcomeGuide.dismiss")} align="end">
                <button
                  type="button"
                  aria-label={t("note.welcomeGuide.dismiss")}
                  onClick={handleWelcomeGuideDismiss}
                  className={`grid h-5 w-5 shrink-0 place-items-center rounded-md transition ${btnHoverClass}`}
                  style={{ color: theme.muted }}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </Tooltip>
            </div>
            <div className="mt-2 flex items-center justify-between gap-2 pt-0.5">
              <button
                type="button"
                onClick={handleWelcomeGuideLogin}
                className="inline-flex h-6 items-center justify-center rounded-md bg-[#E8844E] px-2.5 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
              >
                {t("note.welcomeGuide.action")}
              </button>
              <button
                type="button"
                onClick={handleWelcomeGuideDismiss}
                className={`inline-flex h-6 items-center justify-center rounded-md px-2 text-[11px] font-medium transition ${btnHoverClass}`}
                style={{ color: theme.muted }}
              >
                {t("note.welcomeGuide.dismiss")}
              </button>
            </div>
          </div>
        )}

        {/* Overflow tabs dropdown popover (expanded state; collapsed state uses external note-popup window) */}
        {overflowOpen && overflowTabs.length > 0 && !collapsed && (
            <div
              ref={overflowPopoverRef}
              onDoubleClick={(e) => e.stopPropagation()}
              onMouseDown={(e) => e.stopPropagation()}
              onPointerEnter={handleOverflowPopoverEnter}
              onPointerLeave={handleOverflowPopoverLeave}
              className="dn-popover-in absolute top-10 z-30 w-[216px] max-w-[calc(100vw-16px)] rounded-xl p-1.5 shadow-xl"
              style={{
                left: `${overflowPos?.left ?? 8}px`,
                backgroundColor: theme.bg,
                border: `1px solid ${theme.border}`,
                color: theme.text,
              }}
            >
              {overflowMode === "hover" &&
                overflowPos &&
                overflowPos.bridgeWidth > 0 && (
                  <div
                    aria-hidden="true"
                    className="pointer-events-auto absolute"
                    style={{
                      top: "-10px",
                      height: "10px",
                      left: `${overflowPos.bridgeLeft}px`,
                      width: `${overflowPos.bridgeWidth}px`,
                    }}
                  />
                )}
              <div
                className="flex items-center justify-between px-2 pb-1.5 pt-1 text-[10.5px] font-semibold"
                style={{ color: theme.muted }}
              >
                <span>{t("note.overflowTabsTitle", { count: overflowTabs.length })}</span>
                <span className="font-normal opacity-75">{t("note.clickToSwitch")}</span>
              </div>
              <div
                className={`max-h-[220px] overflow-y-auto [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full ${
                  theme.isDark
                    ? "[&::-webkit-scrollbar-thumb]:bg-white/[0.22] hover:[&::-webkit-scrollbar-thumb]:bg-white/[0.32]"
                    : "[&::-webkit-scrollbar-thumb]:bg-black/[0.16] hover:[&::-webkit-scrollbar-thumb]:bg-black/[0.26]"
                }`}
              >
                {overflowTabs.map(({ tab, slotNumber }) => {
                  const tabTheme = NOTE_THEMES[tab.color] ?? NOTE_THEMES.yellow;
                  const shortcutHint =
                    slotNumber <= 9
                      ? formatShortcutLabel(`CmdOrCtrl+${slotNumber}`)
                      : "";

                  return (
                    <div
                      key={tab.id}
                      role="button"
                      tabIndex={0}
                      onPointerDown={(e) => handleTabPointerDown(e, tab.id)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          void handleSwitchTab(tab.id);
                        }
                      }}
                      className={`group/dd flex h-[30px] cursor-default items-center gap-2 rounded-[7px] pl-2 pr-1.5 text-xs transition-colors ${
                        theme.isDark
                          ? "hover:bg-white/[0.09]"
                          : "hover:bg-black/[0.055]"
                      }`}
                    >
                      <span
                        className="h-2 w-2 shrink-0 rounded-full"
                        style={{
                          backgroundColor: tabTheme.swatch,
                          boxShadow: "inset 0 0 0 1px rgba(0, 0, 0, 0.12)",
                        }}
                      />
                      <span className="min-w-0 flex-1 truncate">
                        {tab.title}
                      </span>
                      {shortcutHint && (
                        <kbd
                          className="shrink-0 font-mono text-[10px]"
                          style={{ color: theme.muted }}
                        >
                          {shortcutHint}
                        </kbd>
                      )}
                      <Tooltip content={t("note.hideThisNote")} side="left">
                        <button
                          type="button"
                          aria-label={t("note.hideTabAria", { title: tab.title })}
                          data-tab-close="true"
                          onPointerDown={(e) => e.stopPropagation()}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleCloseTab(tab.id);
                          }}
                          className={`grid h-5 w-5 shrink-0 place-items-center rounded-[5px] opacity-0 transition group-hover/dd:opacity-70 hover:!opacity-100 ${btnHoverClass}`}
                          style={{ color: theme.muted }}
                        >
                          <X className="h-[11px] w-[11px] stroke-[2.2]" />
                        </button>
                      </Tooltip>
                    </div>
                  );
                })}
              </div>
              <div
                className="my-1.5 h-px"
                style={{ backgroundColor: theme.border }}
              />
              <button
                type="button"
                onClick={() => void handleCreateTab()}
                className={`flex h-[30px] w-full items-center justify-between gap-2 rounded-[7px] px-2 text-left text-xs font-medium transition ${
                  theme.isDark ? "hover:bg-white/10" : "hover:bg-black/8"
                }`}
                style={{ color: theme.text }}
              >
                <span className="flex min-w-0 items-center gap-2">
                  <Plus className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">{t("note.newTab")}</span>
                </span>
                <kbd
                  className="shrink-0 font-mono text-[10px]"
                  style={{ color: theme.muted }}
                >
                  {newNoteTabShortcut}
                </kbd>
              </button>
            </div>
          )}
      </header>

      {/* Merge preview floating pill */}
      {mergePreview?.active && (
        <div
          role="status"
          aria-live="polite"
          className="dn-popover-in pointer-events-none absolute left-1/2 z-40 -translate-x-1/2 rounded-full px-3 py-1 text-[11px] font-semibold whitespace-nowrap text-white shadow-lg"
          style={{
            top: collapsed ? "6px" : "44px",
            backgroundColor: theme.accent,
          }}
        >
          {t("note.dropToMerge", { count: mergePreview.incomingCount })}
        </div>
      )}

      {/* Drag-out detach floating banner */}
      {tabDrag?.started && tabDrag.detachReady && (
        <div
          role="status"
          aria-live="polite"
          className="dn-popover-in pointer-events-none absolute left-1/2 z-40 -translate-x-1/2 rounded-full px-3 py-1 text-[11px] font-semibold whitespace-nowrap text-white shadow-lg"
          style={{
            top: collapsed ? "6px" : "44px",
            backgroundColor: theme.accent,
          }}
        >
          {t("note.dropToDetach")}
        </div>
      )}

      {(titleError || unsavedErrorsByNote[note.meta.id]) && (
        <div
          role="alert"
          className="absolute left-2 right-2 top-10 z-40 flex items-start gap-1.5 rounded-md border border-red-300 bg-red-50/95 px-2.5 py-1 text-[11px] font-medium text-red-600 shadow-md"
          style={{
            animation: "daynote-title-error-in 140ms ease-out",
          }}
        >
          {unsavedErrorsByNote[note.meta.id] && (
            <span className="mt-[1px] shrink-0 rounded bg-red-600 px-1 py-0.5 text-[10px] font-semibold leading-none text-white">
              {t("note.unsavedBadge")}
            </span>
          )}
          <span className="min-w-0 flex-1 break-words leading-snug">
            {titleError ?? unsavedErrorsByNote[note.meta.id]}
          </span>
        </div>
      )}

      {/* Keep MarkdownEditor mounted even when collapsed or docked-hidden to preserve undo history & scroll */}
      <main
        className={collapsed ? "hidden" : "relative min-h-0 flex-1 select-text"}
      >
        <MarkdownEditor
          ref={editorRef}
          key={note.meta.id}
          value={note.content}
          onChange={scheduleContentSave}
          isDark={theme.isDark}
          onOpenLink={handleOpenLink}
          onOpenWikilink={handleOpenWikilink}
          noteTitles={noteTitles}
          onPasteImage={handlePasteImage}
          onPasteImageError={showTitleError}
          resolveImageSrc={handleResolveImageSrc}
          initialFoldedHeadings={note.meta.foldedHeadings}
          onFoldedHeadingsChange={handleFoldedHeadingsChange}
          onSelectionHoldChange={handleSelectionHoldChange}
        />
        {noteFontBadge && (
          <div
            aria-live="polite"
            className="pointer-events-none absolute bottom-2.5 left-3 z-30 rounded-full border px-2 py-0.5 font-mono text-[10.5px] font-medium shadow-xs"
            style={{
              backgroundColor: theme.headerBg,
              borderColor: theme.border,
              color: theme.text,
            }}
          >
            {noteFontBadge}
          </div>
        )}
      </main>

      {/* Classic full-edge peek strip overlay when docked and hidden in strip mode */}
      {showStripDockOverlay && (
        <div
          aria-hidden="true"
          data-dock-handle="strip"
          className="pointer-events-none absolute inset-0 z-40"
          style={{
            backgroundColor: theme.headerBg,
          }}
        />
      )}

      {/* Bookmark-tag overlay for non-Windows / browser preview when docked and hidden (Windows uses a native layered popup handle) */}
      {showWebDockHandleOverlay && (
        <div
          aria-hidden="true"
          data-dock-handle="tag"
          onMouseDown={(e) => e.preventDefault()}
          className="pointer-events-auto absolute inset-0 z-40 cursor-pointer"
          style={{
            backgroundColor: theme.bg,
          }}
        >
          {dockEdge === "left" && (
            <div
              className="absolute right-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderTop: `1px solid ${theme.border}`,
                borderRight: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderTopRightRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
          {dockEdge === "right" && (
            <div
              className="absolute left-0"
              style={{
                width: `${tagThickness}px`,
                height: `${tagLength}px`,
                top: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateY(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderTop: `1px solid ${theme.border}`,
                borderLeft: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderTopLeftRadius: `${tagRadius}px`,
                borderBottomLeftRadius: `${tagRadius}px`,
              }}
            />
          )}
          {dockEdge === "top" && (
            <div
              className="absolute bottom-0"
              style={{
                height: `${tagThickness}px`,
                width: `${tagLength}px`,
                left: tagOffset !== undefined ? `${tagOffset}px` : "50%",
                transform:
                  tagOffset !== undefined ? undefined : "translateX(-50%)",
                backgroundColor: theme.headerBg,
                backgroundImage: dockHandleGradient,
                borderLeft: `1px solid ${theme.border}`,
                borderBottom: `1px solid ${theme.border}`,
                borderRight: `1px solid ${theme.border}`,
                borderBottomLeftRadius: `${tagRadius}px`,
                borderBottomRightRadius: `${tagRadius}px`,
              }}
            />
          )}
        </div>
      )}
    </div>
  );
}
