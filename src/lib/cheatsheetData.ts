import type { InsertMarkdownPayload } from "./bridge";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutLabel,
  type ShortcutConfig,
} from "../types/settings";

export type SyntaxPreviewKind =
  | "bold"
  | "italic"
  | "strike"
  | "highlight"
  | "code"
  | "h1"
  | "h2"
  | "h3"
  | "fold"
  | "ul"
  | "ol"
  | "todo"
  | "done"
  | "qtodo"
  | "quote"
  | "hr"
  | "link"
  | "wikilink"
  | "image"
  | "yaml";

export interface SyntaxItem {
  id: string;
  label: string;
  previewKind: SyntaxPreviewKind;
  src: string;
  shortcut?: string;
  insert?: InsertMarkdownPayload;
  static?: boolean;
  staticDescription?: string;
  keywords: string;
}

export interface SyntaxCategory {
  category: string;
  items: SyntaxItem[];
}

export interface ShortcutEntry {
  id: string;
  label: string;
  /** Formatted key sequence (e.g. `Ctrl+B`, `F2`, `Esc`) or descriptive gesture when `isGesture` is true. */
  keys: string | null;
  isGesture?: boolean;
}

export interface ShortcutGroup {
  category: string;
  items: ShortcutEntry[];
}

export const SYNTAX_CATEGORIES: SyntaxCategory[] = [
  {
    category: "文本样式",
    items: [
      {
        id: "bold",
        label: "粗体",
        previewKind: "bold",
        src: "**粗体**",
        shortcut: "CmdOrCtrl+B",
        insert: { prefix: "**", suffix: "**", placeholder: "粗体", block: false },
        keywords: "粗体 加粗 bold **",
      },
      {
        id: "italic",
        label: "斜体",
        previewKind: "italic",
        src: "*斜体*",
        shortcut: "CmdOrCtrl+I",
        insert: { prefix: "*", suffix: "*", placeholder: "斜体", block: false },
        keywords: "斜体 italic em *",
      },
      {
        id: "strike",
        label: "删除线",
        previewKind: "strike",
        src: "~~删除线~~",
        shortcut: "CmdOrCtrl+Shift+X",
        insert: { prefix: "~~", suffix: "~~", placeholder: "删除线", block: false },
        keywords: "删除线 del strike ~~",
      },
      {
        id: "highlight",
        label: "高亮",
        previewKind: "highlight",
        src: "==高亮==",
        shortcut: "CmdOrCtrl+Shift+H",
        insert: { prefix: "==", suffix: "==", placeholder: "高亮", block: false },
        keywords: "高亮 荧光笔 highlight mark ==",
      },
      {
        id: "code",
        label: "行内代码",
        previewKind: "code",
        src: "`行内代码`",
        shortcut: "CmdOrCtrl+E",
        insert: { prefix: "`", suffix: "`", placeholder: "code", block: false },
        keywords: "行内代码 代码 code `",
      },
    ],
  },
  {
    category: "标题与折叠",
    items: [
      {
        id: "h1",
        label: "一级标题",
        previewKind: "h1",
        src: "# 标题",
        insert: { prefix: "# ", placeholder: "标题", block: true },
        keywords: "一级标题 标题 h1 #",
      },
      {
        id: "h2",
        label: "二级标题",
        previewKind: "h2",
        src: "## 标题",
        insert: { prefix: "## ", placeholder: "标题", block: true },
        keywords: "二级标题 标题 h2 ##",
      },
      {
        id: "h3",
        label: "三级标题",
        previewKind: "h3",
        src: "### 标题",
        insert: { prefix: "### ", placeholder: "标题", block: true },
        keywords: "三级标题 标题 h3 ###",
      },
      {
        id: "fold",
        label: "折叠标题",
        previewKind: "fold",
        src: "点击行首 ▾",
        static: true,
        staticDescription: "▾ 折叠此标题下内容",
        keywords: "折叠标题 折叠 heading fold ▾",
      },
    ],
  },
  {
    category: "列表与待办",
    items: [
      {
        id: "ul",
        label: "无序列表",
        previewKind: "ul",
        src: "- 项目",
        insert: { prefix: "- ", placeholder: "列表项", block: true },
        keywords: "无序列表 列表 ul bullet -",
      },
      {
        id: "ol",
        label: "有序列表",
        previewKind: "ol",
        src: "1. 项目",
        insert: { prefix: "1. ", placeholder: "列表项", block: true },
        keywords: "有序列表 列表 ol 1.",
      },
      {
        id: "todo",
        label: "待办事项",
        previewKind: "todo",
        src: "- [ ] 待办",
        shortcut: "CmdOrCtrl+L",
        insert: { prefix: "- [ ] ", placeholder: "待办事项", block: true },
        keywords: "待办事项 待办 任务 todo task - [ ]",
      },
      {
        id: "done",
        label: "已完成",
        previewKind: "done",
        src: "- [x] 已完成",
        insert: { prefix: "- [x] ", placeholder: "已完成", block: true },
        keywords: "已完成 完成 待办 done [x]",
      },
      {
        id: "qtodo",
        label: "快速待办",
        previewKind: "qtodo",
        src: "[] 空格 / 【】 空格",
        static: true,
        staticDescription: "行首快速创建待办",
        keywords: "快速待办 待办 快捷 创建 todo shorthand [] 【】",
      },
    ],
  },
  {
    category: "引用与分隔",
    items: [
      {
        id: "quote",
        label: "引用",
        previewKind: "quote",
        src: "> 引用",
        insert: { prefix: "> ", placeholder: "引用文字", block: true },
        keywords: "引用 块引用 quote blockquote >",
      },
      {
        id: "hr",
        label: "分隔线",
        previewKind: "hr",
        src: "---",
        insert: { prefix: "---", block: true },
        keywords: "分隔线 分割线 hr ---",
      },
    ],
  },
  {
    category: "链接、图片与属性",
    items: [
      {
        id: "link",
        label: "外部链接",
        previewKind: "link",
        src: "[文字](url)",
        shortcut: "CmdOrCtrl+K",
        insert: { prefix: "[", suffix: "](https://)", placeholder: "链接文字", block: false },
        keywords: "外部链接 链接 超链接 link url []()",
      },
      {
        id: "wikilink",
        label: "双链笔记",
        previewKind: "wikilink",
        src: "[[便签标题]]",
        insert: { prefix: "[[", suffix: "]]", placeholder: "便签标题", block: false },
        keywords: "双链笔记 双链 内部链接 wikilink [[",
      },
      {
        id: "image",
        label: "嵌入图片",
        previewKind: "image",
        src: "![[图.png|240]]",
        static: true,
        staticDescription: "嵌入图片 / Ctrl+V 粘贴",
        keywords: "嵌入图片 图片 粘贴 image ![[ ctrl+v",
      },
      {
        id: "yaml",
        label: "YAML 属性",
        previewKind: "yaml",
        src: "--- tags: [工作] ---",
        static: true,
        staticDescription: "YAML 属性卡",
        keywords: "yaml 属性 frontmatter tags ---",
      },
    ],
  },
];

export function buildShortcutGroups(shortcuts: ShortcutConfig): ShortcutGroup[] {
  return [
    {
      category: "全局",
      items: [
        {
          id: "global-new-note",
          label: "新建便签",
          keys: formatShortcutLabel(shortcuts.newNote) || null,
        },
        {
          id: "global-show-all",
          label: "显示全部便签",
          keys: formatShortcutLabel(shortcuts.showAll) || null,
        },
        {
          id: "global-hide-all",
          label: "隐藏全部便签",
          keys: formatShortcutLabel(shortcuts.hideAll) || null,
        },
        {
          id: "global-cheatsheet",
          label: "语法与快捷键速查",
          keys: formatShortcutLabel(shortcuts.cheatSheet) || null,
        },
      ],
    },
    {
      category: "编辑",
      items: [
        {
          id: "edit-bold",
          label: "加粗",
          keys: formatShortcutLabel("CmdOrCtrl+B"),
        },
        {
          id: "edit-italic",
          label: "斜体",
          keys: formatShortcutLabel("CmdOrCtrl+I"),
        },
        {
          id: "edit-strike",
          label: "删除线",
          keys: formatShortcutLabel("CmdOrCtrl+Shift+X"),
        },
        {
          id: "edit-highlight",
          label: "高亮",
          keys: formatShortcutLabel("CmdOrCtrl+Shift+H"),
        },
        {
          id: "edit-code",
          label: "行内代码",
          keys: formatShortcutLabel("CmdOrCtrl+E"),
        },
        {
          id: "edit-link",
          label: "插入链接",
          keys: formatShortcutLabel("CmdOrCtrl+K"),
        },
        {
          id: "edit-todo",
          label: "添加或切换待办",
          keys: formatShortcutLabel("CmdOrCtrl+L"),
        },
        {
          id: "edit-todo-enter",
          label: "待办续行（空行再按退出）",
          keys: "Enter",
        },
        {
          id: "edit-wikilink",
          label: "双链补全",
          keys: "[[ 后 ↑ ↓ Enter",
          isGesture: true,
        },
      ],
    },
    {
      category: "便签窗口",
      items: [
        {
          id: "win-rename",
          label: "重命名",
          keys: "F2",
        },
        {
          id: "win-collapse",
          label: "折叠 / 展开",
          keys: "双击标题栏",
          isGesture: true,
        },
        {
          id: "win-dock-hide",
          label: "收起贴边便签",
          keys: "Esc",
        },
        {
          id: "win-cheatsheet",
          label: "打开语法速查",
          keys: formatShortcutLabel("CmdOrCtrl+Slash"),
        },
      ],
    },
    {
      category: "标签页",
      items: [
        {
          id: "tab-new",
          label: "新建标签页",
          keys: formatShortcutLabel("CmdOrCtrl+T"),
        },
        {
          id: "tab-close",
          label: "隐藏当前标签页",
          keys: formatShortcutLabel("CmdOrCtrl+W"),
        },
        {
          id: "tab-cycle",
          label: "切换下一个 / 上一个标签",
          keys: "Ctrl+Tab · Ctrl+Shift+Tab",
        },
        {
          id: "tab-jump",
          label: "切换到第 N 个标签",
          keys: formatShortcutLabel("CmdOrCtrl+1…9"),
        },
        {
          id: "tab-drag",
          label: "合并 / 拆分标签",
          keys: "拖入标题栏 · 拖出窗口",
          isGesture: true,
        },
      ],
    },
  ];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] =
  buildShortcutGroups(DEFAULT_SHORTCUTS);

export function matchesSyntaxQuery(
  item: SyntaxItem,
  category: string,
  normalizedQuery: string
): boolean {
  if (!normalizedQuery) return true;
  const haystack = [
    category,
    item.label,
    item.src,
    item.staticDescription ?? "",
    item.keywords,
    item.shortcut ? formatShortcutLabel(item.shortcut) : "",
  ]
    .join(" ")
    .toLowerCase();
  return haystack.includes(normalizedQuery);
}

export function matchesShortcutQuery(
  entry: ShortcutEntry,
  category: string,
  normalizedQuery: string
): boolean {
  if (!normalizedQuery) return true;
  const haystack = [category, entry.label, entry.keys ?? ""]
    .join(" ")
    .toLowerCase();
  return haystack.includes(normalizedQuery);
}
