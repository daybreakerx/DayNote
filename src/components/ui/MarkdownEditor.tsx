import { toggleTodoOnSelection } from "@daybreakerx/markdown-editor/core";
import {
  ObsidianMarkdownEditor,
  type ObsidianMarkdownEditorHandle,
} from "@daybreakerx/markdown-editor/react";
import type { EditorState, Extension } from "@codemirror/state";
import { EditorView, ViewPlugin } from "@codemirror/view";
import { ListTodo } from "lucide-react";
import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
} from "react";
import type { InsertMarkdownPayload } from "../../lib/bridge";
import { toSharedInsertPayload } from "../../lib/insertMarkdownPayload";
import { adaptResolvedImageSrc } from "../../lib/resolveImageSrc";
import {
  createSelectionHoldController,
  type SelectionHoldController,
} from "../../lib/selectionHold";
import { formatShortcutLabel } from "../../types/settings";
import {
  MAX_LOCAL_IMAGE_BYTES,
  runWithImagePasteLimit,
} from "../../lib/imagePaste";
import { getEditorLabels, useI18n } from "../../lib/i18n";
import { Tooltip } from "./Tooltip";

/**
 * 桌面端是否允许渲染 SVG 图片（含本地 `.svg` 与 Markdown 内联的 `data:image/svg+xml`）。
 *
 * 共享编辑器默认只放行光栅图（png/jpeg/webp/gif），SVG 需显式声明。
 * 当前按「收紧」策略设为 false：SVG 图片会显示为「无法加载图片」。
 * 若要恢复切换前的行为（本地 .svg 可正常显示），改为 true 即可。
 */
const ALLOW_SVG_IMAGES = false;

export interface MarkdownEditorHandle {
  insertMarkdown: (payload: InsertMarkdownPayload) => void;
  requestMeasure: (options?: { preserveScroll?: boolean }) => void;
}

interface MarkdownEditorProps {
  value: string;
  onChange: (next: string) => void;
  isDark?: boolean;
  onOpenLink?: (url: string) => void;
  onOpenWikilink?: (target: string) => void;
  noteTitles?: string[];
  onPasteImage?: (mimeType: string, bytes: Uint8Array) => Promise<string | null>;
  onPasteImageError?: (message: string) => void;
  resolveImageSrc?: (src: string) => Promise<string | null>;
  initialFoldedHeadings?: string[];
  onFoldedHeadingsChange?: (fingerprints: string[]) => void;
  onSelectionHoldChange?: (holding: boolean) => void;
}

function getEditorSelectionKey(state: EditorState): string | null {
  const nonEmpty = state.selection.ranges.filter((range) => !range.empty);
  if (nonEmpty.length === 0) return null;
  return nonEmpty.map((range) => `${range.from}:${range.to}`).join(",");
}

function createSelectionHoldExtension(
  controllerRef: { current: SelectionHoldController }
): Extension {
  return EditorView.updateListener.of((update) => {
    if (!update.selectionSet && !update.focusChanged && !update.docChanged) {
      return;
    }
    const ctrl = controllerRef.current;
    const isWindowFocused =
      typeof document === "undefined" ? true : document.hasFocus();
    ctrl.setFocused(update.view.hasFocus && isWindowFocused);
    ctrl.setSelectionKey(getEditorSelectionKey(update.state));
  });
}

/**
 * 捕获 CodeMirror `EditorView` 实例的扩展。
 *
 * 共享编辑器不暴露 view 引用，但桌面端需要它来驱动自有的「添加/切换待办」悬浮按钮
 * （保留带快捷键提示的自定义 Tooltip 外观）。这里只借用 `extraExtensions` 拿到实例，
 * 待办切换逻辑仍然复用共享包的 `toggleTodoOnSelection`，不重复实现。
 */
function createViewCaptureExtension(sink: {
  current: EditorView | null;
}): Extension {
  return ViewPlugin.define((view) => {
    sink.current = view;
    return {
      destroy() {
        if (sink.current === view) sink.current = null;
      },
    };
  });
}

export const MarkdownEditor = forwardRef<
  MarkdownEditorHandle,
  MarkdownEditorProps
>(function MarkdownEditor(
  {
    value,
    onChange,
    isDark = false,
    onOpenLink,
    onOpenWikilink,
    noteTitles,
    onPasteImage,
    onPasteImageError,
    resolveImageSrc,
    initialFoldedHeadings,
    onFoldedHeadingsChange,
    onSelectionHoldChange,
  },
  ref
) {
  const innerRef = useRef<ObsidianMarkdownEditorHandle | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onSelectionHoldChangeRef = useRef(onSelectionHoldChange);
  onSelectionHoldChangeRef.current = onSelectionHoldChange;
  const selectionHoldRef = useRef<SelectionHoldController | null>(null);
  if (!selectionHoldRef.current) {
    selectionHoldRef.current = createSelectionHoldController((holding) => {
      onSelectionHoldChangeRef.current?.(holding);
    });
  }
  const selectionHoldController = selectionHoldRef.current;

  useEffect(() => {
    if (typeof window === "undefined") return;
    const handleWindowBlur = () => {
      selectionHoldController.setFocused(false);
    };
    const handleWindowFocus = () => {
      const view = viewRef.current;
      selectionHoldController.setFocused(Boolean(view?.hasFocus));
    };
    window.addEventListener("blur", handleWindowBlur);
    window.addEventListener("focus", handleWindowFocus);
    return () => {
      window.removeEventListener("blur", handleWindowBlur);
      window.removeEventListener("focus", handleWindowFocus);
      selectionHoldController.reset();
    };
  }, [selectionHoldController]);

  useImperativeHandle(
    ref,
    () => ({
      insertMarkdown(payload: InsertMarkdownPayload) {
        innerRef.current?.insertMarkdown(toSharedInsertPayload(payload));
      },
      requestMeasure(options?: { preserveScroll?: boolean }) {
        innerRef.current?.requestMeasure(options);
      },
    }),
    []
  );

  const { locale, t } = useI18n();

  // 稳定引用的回调，避免共享编辑器因 props 身份变化而重建图片 Widget / 触发重排。
  const onPasteImageRef = useRef(onPasteImage);
  onPasteImageRef.current = onPasteImage;
  const onPasteImageErrorRef = useRef(onPasteImageError);
  onPasteImageErrorRef.current = onPasteImageError;
  const resolveImageSrcRef = useRef(resolveImageSrc);
  resolveImageSrcRef.current = resolveImageSrc;

  const handleUploadImage = useCallback(
    async (file: File) => {
      const handler = onPasteImageRef.current;
      if (!handler) return null;
      if (file.size > MAX_LOCAL_IMAGE_BYTES) {
        onPasteImageErrorRef.current?.(t("note.imageTooLargeLocalLimit"));
        return null;
      }
      return runWithImagePasteLimit(async () => {
        try {
          const buffer = await file.arrayBuffer();
          const relPath = await handler(
            file.type || "image/png",
            new Uint8Array(buffer)
          );
          return relPath ? { refPath: relPath } : null;
        } catch {
          // 保存或读取剪贴板图片失败时静默，由上层回调负责提示用户。
          return null;
        }
      });
    },
    [t]
  );

  const handleResolveImageSrc = useCallback(async (src: string) => {
    const resolver = resolveImageSrcRef.current;
    if (!resolver) {
      const trimmed = src.trim();
      return /^(?:https?:\/\/|data:image\/)/i.test(trimmed) ? trimmed : null;
    }
    try {
      return adaptResolvedImageSrc(await resolver(src));
    } catch {
      return null;
    }
  }, []);

  const extraExtensions = useMemo(
    () => [
      createViewCaptureExtension(viewRef),
      createSelectionHoldExtension(
        selectionHoldRef as { current: SelectionHoldController }
      ),
    ],
    []
  );

  const handleToggleTodo = useCallback(() => {
    const view = viewRef.current;
    if (!view) return;
    toggleTodoOnSelection(view);
    view.focus();
  }, []);

  const editorLabels = useMemo(() => getEditorLabels(locale), [locale]);
  const todoShortcutLabel = formatShortcutLabel("CmdOrCtrl+L");

  const handleClipboardConsume = useCallback(() => {
    selectionHoldController.markCopiedOrCut();
  }, [selectionHoldController]);

  return (
    <div
      data-theme={isDark ? "dark" : "light"}
      className="dn-editor-host group relative h-full w-full overflow-hidden"
      onCopyCapture={handleClipboardConsume}
      onCutCapture={handleClipboardConsume}
    >
      <ObsidianMarkdownEditor
        ref={innerRef}
        value={value}
        onChange={onChange}
        mode="live"
        allowSvgImages={ALLOW_SVG_IMAGES}
        showTodoFab={false}
        noteTitles={noteTitles}
        onOpenLink={onOpenLink}
        onOpenWikilink={onOpenWikilink}
        resolveImageSrc={handleResolveImageSrc}
        onUploadImage={onPasteImage ? handleUploadImage : undefined}
        initialFoldedHeadings={initialFoldedHeadings}
        onFoldedHeadingsChange={onFoldedHeadingsChange}
        labels={editorLabels}
        extraExtensions={extraExtensions}
      />
      <div className="dn-todo-fab-wrap pointer-events-none absolute bottom-2.5 right-2.5 z-20 transition-opacity duration-150">
        <Tooltip
          content={t("editor.todoFabTooltip")}
          shortcut={todoShortcutLabel}
          side="top"
          align="end"
        >
          <button
            type="button"
            aria-label={t("editor.todoFabAria")}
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
    </div>
  );
});
