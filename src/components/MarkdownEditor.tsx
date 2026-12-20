import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { Annotation, EditorState, Prec } from "@codemirror/state";
import { EditorView, keymap, placeholder } from "@codemirror/view";
import { ListTodo } from "lucide-react";
import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import { createFormatCommandsExtension } from "../editor/formatCommands";
import { parseFrontmatterBlock } from "../editor/frontmatter";
import {
  applyFoldedHeadingFingerprints,
  createHeadingFoldExtension,
} from "../editor/headingFold";
import { applyInsertMarkdown } from "../editor/insertMarkdown";
import {
  createLivePreviewExtension,
  refreshLivePreviewEffect,
} from "../editor/livePreview";
import {
  createTodoExtension,
  toggleTodoOnSelection,
} from "../editor/todoCommands";
import {
  findWikilinkQueryAtCursor,
  getWikilinkCompletionItems,
  type WikilinkCompletionItem,
} from "../editor/wikilinks";
import type { InsertMarkdownPayload } from "../lib/bridge";
import { formatShortcutLabel } from "../types/settings";
import { Tooltip } from "./Tooltip";

const externalSyncAnnotation = Annotation.define<boolean>();

export interface MarkdownEditorHandle {
  insertMarkdown: (payload: InsertMarkdownPayload) => void;
}

interface MarkdownEditorProps {
  value: string;
  onChange: (next: string) => void;
  onOpenLink?: (url: string) => void;
  onOpenWikilink?: (target: string) => void;
  noteTitles?: string[];
  onPasteImage?: (mimeType: string, bytes: Uint8Array) => Promise<string | null>;
  resolveImageSrc?: (src: string) => Promise<string | null>;
  initialFoldedHeadings?: string[];
  onFoldedHeadingsChange?: (fingerprints: string[]) => void;
}

interface CompletionState {
  items: WikilinkCompletionItem[];
  activeIndex: number;
  left: number;
  top: number;
  from: number;
  to: number;
  query: string;
}

export const MarkdownEditor = forwardRef<
  MarkdownEditorHandle,
  MarkdownEditorProps
>(function MarkdownEditor(
  {
    value,
    onChange,
    onOpenLink,
    onOpenWikilink,
    noteTitles,
    onPasteImage,
    resolveImageSrc,
    initialFoldedHeadings,
    onFoldedHeadingsChange,
  },
  ref
) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);

  useImperativeHandle(
    ref,
    () => ({
      insertMarkdown(payload: InsertMarkdownPayload) {
        const view = viewRef.current;
        if (!view) return;
        applyInsertMarkdown(view, payload);
      },
    }),
    []
  );
  const onChangeRef = useRef(onChange);
  const onOpenLinkRef = useRef(onOpenLink);
  const onOpenWikilinkRef = useRef(onOpenWikilink);
  const onPasteImageRef = useRef(onPasteImage);
  const resolveImageSrcRef = useRef(resolveImageSrc);
  const onFoldedHeadingsChangeRef = useRef(onFoldedHeadingsChange);
  const initialFoldedHeadingsRef = useRef(initialFoldedHeadings);
  onChangeRef.current = onChange;
  onOpenLinkRef.current = onOpenLink;
  onOpenWikilinkRef.current = onOpenWikilink;
  onPasteImageRef.current = onPasteImage;
  resolveImageSrcRef.current = resolveImageSrc;
  onFoldedHeadingsChangeRef.current = onFoldedHeadingsChange;
  initialFoldedHeadingsRef.current = initialFoldedHeadings;

  const normalizedTitles = (noteTitles ?? [])
    .map((title) => title.trim())
    .filter(Boolean);
  const noteTitlesListRef = useRef<string[]>(normalizedTitles);
  const noteTitlesRef = useRef<ReadonlySet<string>>(new Set());
  noteTitlesListRef.current = normalizedTitles;
  noteTitlesRef.current = new Set(
    normalizedTitles.map((title) => title.toLowerCase())
  );
  const noteTitlesSignature = normalizedTitles
    .map((title) => title.toLowerCase())
    .join("\u0000");
  const previousTitlesSignatureRef = useRef(noteTitlesSignature);

  const completionRef = useRef<CompletionState | null>(null);
  const [completion, setCompletion] = useState<CompletionState | null>(null);
  const [editorFocused, setEditorFocused] = useState(false);

  const handleToggleTodo = useCallback(() => {
    const view = viewRef.current;
    if (!view) return;
    toggleTodoOnSelection(view);
    view.focus();
  }, []);

  const applyCompletion = useCallback((next: CompletionState | null) => {
    completionRef.current = next;
    setCompletion(next);
  }, []);

  const refreshCompletion = useCallback(
    (view: EditorView) => {
      const host = hostRef.current;
      if (!host || !view.hasFocus) {
        if (completionRef.current) applyCompletion(null);
        return;
      }

      const trigger = findWikilinkQueryAtCursor(view.state);
      if (!trigger) {
        if (completionRef.current) applyCompletion(null);
        return;
      }

      const items = getWikilinkCompletionItems(
        trigger.query,
        noteTitlesListRef.current
      );
      if (items.length === 0) {
        if (completionRef.current) applyCompletion(null);
        return;
      }

      const coords = view.coordsAtPos(trigger.to);
      if (!coords) {
        if (completionRef.current) applyCompletion(null);
        return;
      }

      const hostRect = host.getBoundingClientRect();
      const rawLeft = coords.left - hostRect.left;
      const rawTop = coords.bottom - hostRect.top + 6;
      const maxLeft = Math.max(8, hostRect.width - 244);
      const left = Math.min(Math.max(8, rawLeft), maxLeft);
      const estimatedHeight = items.length * 31 + 12;
      let top = rawTop;
      const aboveTop = coords.top - hostRect.top - estimatedHeight - 6;
      if (top + estimatedHeight > hostRect.height && aboveTop >= 8) {
        top = aboveTop;
      }
      const maxTop = Math.max(8, hostRect.height - estimatedHeight);
      top = Math.min(Math.max(8, top), maxTop);
      const prev = completionRef.current;
      const sameTrigger =
        prev !== null && prev.from === trigger.from && prev.query === trigger.query;
      const activeIndex = sameTrigger
        ? Math.min(prev.activeIndex, items.length - 1)
        : 0;

      applyCompletion({
        items,
        activeIndex,
        left,
        top,
        from: trigger.from,
        to: trigger.to,
        query: trigger.query,
      });
    },
    [applyCompletion]
  );

  const acceptCompletionItem = useCallback(
    (view: EditorView, index: number): boolean => {
      const current = completionRef.current;
      if (!current) return false;
      const item = current.items[index];
      if (!item) return false;

      const doc = view.state.doc;
      const to = Math.min(current.to, doc.length);
      const from = Math.min(current.from, to);
      const hasClosing = doc.sliceString(to, Math.min(to + 2, doc.length)) === "]]";
      const insert = hasClosing ? `[[${item.title}` : `[[${item.title}]]`;
      const cursor = from + insert.length + (hasClosing ? 2 : 0);

      applyCompletion(null);
      view.dispatch({
        changes: { from, to, insert },
        selection: { anchor: cursor },
        scrollIntoView: true,
      });
      view.focus();
      return true;
    },
    [applyCompletion]
  );

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    // CodeMirror normalizes CRLF/CR to LF internally; compute the initial
    // caret against the normalized text so offsets always line up.
    const normalizedInitialValue = value.replace(/\r\n?/g, "\n");

    // If the note opens with YAML Frontmatter, place the initial caret on the
    // first body line so the properties card is rendered immediately.
    const initialFrontmatter = parseFrontmatterBlock(normalizedInitialValue);
    let initialAnchor: number | null = null;
    if (initialFrontmatter) {
      let cursor = initialFrontmatter.to;
      if (normalizedInitialValue[cursor] === "\n") cursor += 1;
      if (cursor > initialFrontmatter.to) {
        initialAnchor = Math.min(cursor, normalizedInitialValue.length);
      }
    }

    const completionKeymap = Prec.high(
      keymap.of([
        {
          key: "ArrowDown",
          run: () => {
            const current = completionRef.current;
            if (!current) return false;
            const nextActive = (current.activeIndex + 1) % current.items.length;
            applyCompletion({ ...current, activeIndex: nextActive });
            return true;
          },
        },
        {
          key: "ArrowUp",
          run: () => {
            const current = completionRef.current;
            if (!current) return false;
            const nextActive =
              (current.activeIndex - 1 + current.items.length) %
              current.items.length;
            applyCompletion({ ...current, activeIndex: nextActive });
            return true;
          },
        },
        {
          key: "Enter",
          run: (view) => {
            const current = completionRef.current;
            if (!current) return false;
            return acceptCompletionItem(view, current.activeIndex);
          },
        },
        {
          key: "Tab",
          run: (view) => {
            const current = completionRef.current;
            if (!current) return false;
            return acceptCompletionItem(view, current.activeIndex);
          },
        },
        {
          key: "Escape",
          run: () => {
            if (!completionRef.current) return false;
            applyCompletion(null);
            return true;
          },
        },
      ])
    );

    let disposed = false;

    const pasteHandler = EditorView.domEventHandlers({
      paste(event, view) {
        const handlePasteImage = onPasteImageRef.current;
        if (!handlePasteImage) return false;
        const clipboardData = event.clipboardData;
        if (!clipboardData) return false;

        let file: File | null = null;
        const items = clipboardData.items;
        if (items) {
          for (let i = 0; i < items.length; i += 1) {
            const item = items[i];
            if (!item.type || !item.type.startsWith("image/")) continue;
            const candidate =
              typeof item.getAsFile === "function" ? item.getAsFile() : null;
            if (candidate) {
              file = candidate;
              break;
            }
          }
        }
        if (!file && clipboardData.files) {
          const files = clipboardData.files;
          for (let i = 0; i < files.length; i += 1) {
            const candidate = files[i];
            if (candidate && candidate.type.startsWith("image/")) {
              file = candidate;
              break;
            }
          }
        }
        if (!file) return false;

        event.preventDefault();
        const mimeType = file.type || "image/png";
        const selection = view.state.selection.main;
        const insertFrom = selection.from;
        const insertTo = selection.to;

        void file
          .arrayBuffer()
          .then((buffer) => handlePasteImage(mimeType, new Uint8Array(buffer)))
          .then((relPath) => {
            if (disposed || !relPath) return;
            const doc = view.state.doc;
            const from = Math.min(insertFrom, doc.length);
            const to = Math.min(Math.max(insertTo, from), doc.length);
            const insert = `![](${relPath})`;
            view.dispatch({
              changes: { from, to, insert },
              selection: { anchor: from + insert.length },
              scrollIntoView: true,
            });
            view.focus();
          })
          .catch(() => {
            // 保存或读取剪贴板图片失败时静默，由上层回调负责提示用户。
          });

        return true;
      },
    });

    const state = EditorState.create({
      doc: value,
      selection:
        initialAnchor !== null ? { anchor: initialAnchor } : undefined,
      extensions: [
        history(),
        completionKeymap,
        createTodoExtension(),
        createFormatCommandsExtension(),
        createHeadingFoldExtension({
          onFoldedHeadingsChange: (fingerprints) =>
            onFoldedHeadingsChangeRef.current?.(fingerprints),
        }),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        markdown({ base: markdownLanguage }),
        EditorView.lineWrapping,
        pasteHandler,
        placeholder("写点什么… 支持 Markdown 实时预览"),
        createLivePreviewExtension({
          onOpenLink: (url) => onOpenLinkRef.current?.(url),
          onOpenWikilink: (target) => onOpenWikilinkRef.current?.(target),
          getExistingTitles: () => noteTitlesRef.current,
          resolveImageSrc: (src) => {
            const resolver = resolveImageSrcRef.current;
            if (resolver) return resolver(src);
            const trimmed = src.trim();
            return Promise.resolve(
              /^(?:https?:\/\/|data:image\/)/i.test(trimmed) ? trimmed : null
            );
          },
        }),
        EditorView.updateListener.of((update) => {
          const isExternalSync =
            update.transactions.length > 0 &&
            update.transactions.every((tr) =>
              Boolean(tr.annotation(externalSyncAnnotation))
            );
          if (update.docChanged && !isExternalSync) {
            onChangeRef.current(update.state.doc.toString());
          }
          if (update.focusChanged) {
            setEditorFocused(update.view.hasFocus);
          }
          if (
            update.docChanged ||
            update.selectionSet ||
            update.focusChanged
          ) {
            refreshCompletion(update.view);
          }
        }),
      ],
    });

    const view = new EditorView({ state, parent: host });
    viewRef.current = view;

    if (initialFoldedHeadingsRef.current?.length) {
      applyFoldedHeadingFingerprints(view, initialFoldedHeadingsRef.current);
    }

    const handleScroll = () => {
      if (completionRef.current) refreshCompletion(view);
    };
    host.addEventListener("scroll", handleScroll, { passive: true });

    return () => {
      disposed = true;
      host.removeEventListener("scroll", handleScroll);
      view.destroy();
      viewRef.current = null;
      completionRef.current = null;
    };
    // Initialize editor once per mounted note; external value sync handled below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    const normalizedValue = value.replace(/\r\n?/g, "\n");
    if (current !== normalizedValue) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: normalizedValue },
        annotations: externalSyncAnnotation.of(true),
        userEvent: "sync.external",
      });
      if (initialFoldedHeadingsRef.current?.length) {
        applyFoldedHeadingFingerprints(view, initialFoldedHeadingsRef.current);
      }
    }
  }, [value]);

  useEffect(() => {
    if (previousTitlesSignatureRef.current === noteTitlesSignature) return;
    previousTitlesSignatureRef.current = noteTitlesSignature;
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({ effects: refreshLivePreviewEffect.of(null) });
    refreshCompletion(view);
  }, [noteTitlesSignature, refreshCompletion]);

  const todoShortcutLabel = formatShortcutLabel("CmdOrCtrl+L");

  return (
    <div className="daynote-editor group relative h-full w-full overflow-hidden">
      <div ref={hostRef} className="h-full w-full overflow-y-auto" />
      <div
        className={`pointer-events-none absolute bottom-2.5 right-2.5 z-20 transition-opacity duration-150 ${
          editorFocused
            ? "opacity-90 group-hover:opacity-100"
            : "opacity-0 group-hover:opacity-90 focus-within:opacity-100"
        }`}
      >
        <Tooltip
          content="添加/切换待办"
          shortcut={todoShortcutLabel}
          side="top"
          align="end"
        >
          <button
            type="button"
            aria-label="添加或切换待办"
            onMouseDown={(event) => {
              event.preventDefault();
            }}
            onClick={handleToggleTodo}
            className="dn-todo-fab pointer-events-auto flex h-7 w-7 items-center justify-center rounded-lg shadow-sm backdrop-blur-sm transition active:scale-95"
          >
            <ListTodo className="h-3.5 w-3.5" />
          </button>
        </Tooltip>
      </div>
      {completion && (
        <div
          className="cm-wikilink-complete"
          style={{
            left: `${completion.left}px`,
            top: `${completion.top}px`,
          }}
          role="listbox"
          aria-label="双链补全"
        >
          {completion.items.map((item, index) => {
            const active = index === completion.activeIndex;
            return (
              <button
                key={`${item.isNew ? "new" : "note"}:${item.title}:${index}`}
                type="button"
                role="option"
                aria-selected={active}
                className={`cm-wikilink-complete-item${
                  active ? " is-active" : ""
                }${item.isNew ? " is-new" : ""}`}
                onMouseDown={(event) => {
                  event.preventDefault();
                  const view = viewRef.current;
                  if (view) acceptCompletionItem(view, index);
                }}
                onMouseEnter={() => {
                  const current = completionRef.current;
                  if (!current || current.activeIndex === index) return;
                  applyCompletion({ ...current, activeIndex: index });
                }}
              >
                <span
                  className="cm-wikilink-complete-icon"
                  aria-hidden="true"
                >
                  {item.isNew ? "＋" : "↗"}
                </span>
                <span className="cm-wikilink-complete-label">
                  {item.label}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
});
