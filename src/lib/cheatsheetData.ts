import type { InsertMarkdownPayload } from "./bridge";
import type { ResolvedLocale } from "./i18n";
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

const SYNTAX_CATEGORIES_ZH: SyntaxCategory[] = [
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
        insert: { prefix: "---\n", block: true },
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

const SYNTAX_CATEGORIES_EN: SyntaxCategory[] = [
  {
    category: "Text Formatting",
    items: [
      {
        id: "bold",
        label: "Bold",
        previewKind: "bold",
        src: "**bold**",
        shortcut: "CmdOrCtrl+B",
        insert: { prefix: "**", suffix: "**", placeholder: "bold", block: false },
        keywords: "bold strong weight ** 粗体",
      },
      {
        id: "italic",
        label: "Italic",
        previewKind: "italic",
        src: "*italic*",
        shortcut: "CmdOrCtrl+I",
        insert: { prefix: "*", suffix: "*", placeholder: "italic", block: false },
        keywords: "italic em emphasis * 斜体",
      },
      {
        id: "strike",
        label: "Strikethrough",
        previewKind: "strike",
        src: "~~strike~~",
        shortcut: "CmdOrCtrl+Shift+X",
        insert: { prefix: "~~", suffix: "~~", placeholder: "strikethrough", block: false },
        keywords: "strikethrough del strike ~~ 删除线",
      },
      {
        id: "highlight",
        label: "Highlight",
        previewKind: "highlight",
        src: "==highlight==",
        shortcut: "CmdOrCtrl+Shift+H",
        insert: { prefix: "==", suffix: "==", placeholder: "highlight", block: false },
        keywords: "highlight mark == 高亮",
      },
      {
        id: "code",
        label: "Inline Code",
        previewKind: "code",
        src: "`code`",
        shortcut: "CmdOrCtrl+E",
        insert: { prefix: "`", suffix: "`", placeholder: "code", block: false },
        keywords: "inline code monospace ` 行内代码",
      },
    ],
  },
  {
    category: "Headings & Folding",
    items: [
      {
        id: "h1",
        label: "Heading 1",
        previewKind: "h1",
        src: "# Heading",
        insert: { prefix: "# ", placeholder: "Heading", block: true },
        keywords: "heading 1 title h1 # 一级标题",
      },
      {
        id: "h2",
        label: "Heading 2",
        previewKind: "h2",
        src: "## Heading",
        insert: { prefix: "## ", placeholder: "Heading", block: true },
        keywords: "heading 2 title h2 ## 二级标题",
      },
      {
        id: "h3",
        label: "Heading 3",
        previewKind: "h3",
        src: "### Heading",
        insert: { prefix: "### ", placeholder: "Heading", block: true },
        keywords: "heading 3 title h3 ### 三级标题",
      },
      {
        id: "fold",
        label: "Fold Heading",
        previewKind: "fold",
        src: "Click leading ▾",
        static: true,
        staticDescription: "▾ Fold section under heading",
        keywords: "fold collapse heading section ▾ 折叠",
      },
    ],
  },
  {
    category: "Lists & Tasks",
    items: [
      {
        id: "ul",
        label: "Bullet List",
        previewKind: "ul",
        src: "- Item",
        insert: { prefix: "- ", placeholder: "List item", block: true },
        keywords: "bullet unordered list ul - 无序列表",
      },
      {
        id: "ol",
        label: "Numbered List",
        previewKind: "ol",
        src: "1. Item",
        insert: { prefix: "1. ", placeholder: "List item", block: true },
        keywords: "numbered ordered list ol 1. 有序列表",
      },
      {
        id: "todo",
        label: "Task Item",
        previewKind: "todo",
        src: "- [ ] Task",
        shortcut: "CmdOrCtrl+L",
        insert: { prefix: "- [ ] ", placeholder: "Task item", block: true },
        keywords: "task todo checkbox - [ ] 待办",
      },
      {
        id: "done",
        label: "Completed Task",
        previewKind: "done",
        src: "- [x] Done",
        insert: { prefix: "- [x] ", placeholder: "Completed", block: true },
        keywords: "done completed task todo [x] 已完成",
      },
      {
        id: "qtodo",
        label: "Quick Task",
        previewKind: "qtodo",
        src: "[] Space",
        static: true,
        staticDescription: "Create task at start of line",
        keywords: "quick task todo shorthand [] 快速待办",
      },
    ],
  },
  {
    category: "Quotes & Dividers",
    items: [
      {
        id: "quote",
        label: "Blockquote",
        previewKind: "quote",
        src: "> Quote",
        insert: { prefix: "> ", placeholder: "Quote text", block: true },
        keywords: "quote blockquote > 引用",
      },
      {
        id: "hr",
        label: "Horizontal Rule",
        previewKind: "hr",
        src: "---",
        insert: { prefix: "---\n", block: true },
        keywords: "divider horizontal rule hr --- 分隔线",
      },
    ],
  },
  {
    category: "Links, Images & Properties",
    items: [
      {
        id: "link",
        label: "External Link",
        previewKind: "link",
        src: "[text](url)",
        shortcut: "CmdOrCtrl+K",
        insert: { prefix: "[", suffix: "](https://)", placeholder: "link text", block: false },
        keywords: "external link hyperlink url []() 链接",
      },
      {
        id: "wikilink",
        label: "Wikilink",
        previewKind: "wikilink",
        src: "[[Note Title]]",
        insert: { prefix: "[[", suffix: "]]", placeholder: "Note Title", block: false },
        keywords: "wikilink internal link backlink [[ 双链",
      },
      {
        id: "image",
        label: "Embed Image",
        previewKind: "image",
        src: "![[img.png|240]]",
        static: true,
        staticDescription: "Embed image / paste with Ctrl+V",
        keywords: "embed image paste photo ![[ ctrl+v 图片",
      },
      {
        id: "yaml",
        label: "YAML Properties",
        previewKind: "yaml",
        src: "--- tags: [work] ---",
        static: true,
        staticDescription: "YAML frontmatter card",
        keywords: "yaml properties frontmatter tags --- 属性",
      },
    ],
  },
];

export const SYNTAX_CATEGORIES: SyntaxCategory[] = SYNTAX_CATEGORIES_ZH;

export function getSyntaxCategories(locale: ResolvedLocale = "zh-CN"): SyntaxCategory[] {
  return locale === "en" ? SYNTAX_CATEGORIES_EN : SYNTAX_CATEGORIES_ZH;
}

export function buildShortcutGroups(
  shortcuts: ShortcutConfig,
  locale: ResolvedLocale = "zh-CN"
): ShortcutGroup[] {
  const isEn = locale === "en";
  return [
    {
      category: isEn ? "Global" : "全局",
      items: [
        {
          id: "global-new-note",
          label: isEn ? "New note" : "新建便签",
          keys: formatShortcutLabel(shortcuts.newNote) || null,
        },
        {
          id: "global-show-all",
          label: isEn ? "Show all notes" : "显示全部便签",
          keys: formatShortcutLabel(shortcuts.showAll) || null,
        },
        {
          id: "global-hide-all",
          label: isEn ? "Hide all notes" : "隐藏全部便签",
          keys: formatShortcutLabel(shortcuts.hideAll) || null,
        },
        {
          id: "global-cheatsheet",
          label: isEn ? "Markdown & Shortcuts" : "语法与快捷键速查",
          keys: formatShortcutLabel(shortcuts.cheatSheet) || null,
        },
      ],
    },
    {
      category: isEn ? "Editing" : "编辑",
      items: [
        {
          id: "edit-bold",
          label: isEn ? "Bold" : "加粗",
          keys: formatShortcutLabel("CmdOrCtrl+B"),
        },
        {
          id: "edit-italic",
          label: isEn ? "Italic" : "斜体",
          keys: formatShortcutLabel("CmdOrCtrl+I"),
        },
        {
          id: "edit-strike",
          label: isEn ? "Strikethrough" : "删除线",
          keys: formatShortcutLabel("CmdOrCtrl+Shift+X"),
        },
        {
          id: "edit-highlight",
          label: isEn ? "Highlight" : "高亮",
          keys: formatShortcutLabel("CmdOrCtrl+Shift+H"),
        },
        {
          id: "edit-code",
          label: isEn ? "Inline code" : "行内代码",
          keys: formatShortcutLabel("CmdOrCtrl+E"),
        },
        {
          id: "edit-link",
          label: isEn ? "Insert link" : "插入链接",
          keys: formatShortcutLabel("CmdOrCtrl+K"),
        },
        {
          id: "edit-todo",
          label: isEn ? "Add or toggle task" : "添加或切换待办",
          keys: formatShortcutLabel("CmdOrCtrl+L"),
        },
        {
          id: "edit-todo-enter",
          label: isEn ? "Continue task (Enter on empty line to exit)" : "待办续行（空行再按退出）",
          keys: "Enter",
        },
        {
          id: "edit-wikilink",
          label: isEn ? "Wikilink autocomplete" : "双链补全",
          keys: isEn ? "[[ then ↑ ↓ Enter" : "[[ 后 ↑ ↓ Enter",
          isGesture: true,
        },
      ],
    },
    {
      category: isEn ? "Note Window" : "便签窗口",
      items: [
        {
          id: "win-rename",
          label: isEn ? "Rename" : "重命名",
          keys: "F2",
        },
        {
          id: "win-collapse",
          label: isEn ? "Collapse / expand" : "折叠 / 展开",
          keys: isEn ? "Double-click title bar" : "双击标题栏",
          isGesture: true,
        },
        {
          id: "win-dock-hide",
          label: isEn ? "Hide docked note" : "收起贴边便签",
          keys: "Esc",
        },
        {
          id: "win-cheatsheet",
          label: isEn ? "Open quick reference" : "打开语法速查",
          keys: formatShortcutLabel("CmdOrCtrl+Slash"),
        },
      ],
    },
    {
      category: isEn ? "Tabs" : "标签页",
      items: [
        {
          id: "tab-new",
          label: isEn ? "New tab" : "新建标签页",
          keys: formatShortcutLabel("CmdOrCtrl+T"),
        },
        {
          id: "tab-close",
          label: isEn ? "Hide current tab" : "隐藏当前标签页",
          keys: formatShortcutLabel("CmdOrCtrl+W"),
        },
        {
          id: "tab-cycle",
          label: isEn ? "Next / previous tab" : "切换下一个 / 上一个标签",
          keys: "Ctrl+Tab · Ctrl+Shift+Tab",
        },
        {
          id: "tab-jump",
          label: isEn ? "Switch to tab N" : "切换到第 N 个标签",
          keys: formatShortcutLabel("CmdOrCtrl+1…9"),
        },
        {
          id: "tab-drag",
          label: isEn ? "Merge / detach tab" : "合并 / 拆分标签",
          keys: isEn ? "Drag into title bar · Drag out" : "拖入标题栏 · 拖出窗口",
          isGesture: true,
        },
      ],
    },
  ];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] =
  buildShortcutGroups(DEFAULT_SHORTCUTS, "zh-CN");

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
