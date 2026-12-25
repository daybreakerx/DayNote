export type NoteColor =
  | "yellow"
  | "pink"
  | "mint"
  | "sky"
  | "lavender"
  | "graphite";

export type DockEdge = "left" | "right" | "top";

export type DockHideMode = "strip" | "tag";

export type DockVisualState = "normal" | "expanded" | "hidden";

export interface DockStatePayload {
  windowLabel?: string;
  noteId: string;
  dockEdge: DockEdge | null;
  visualState: DockVisualState;
  autoHidePaused: boolean;
  dockHideMode?: DockHideMode;
  handleOffset?: number;
  handleLength?: number;
  handleThickness?: number;
}

export interface TabSummary {
  id: string;
  title: string;
  color: NoteColor;
}

export interface WindowTabsPayload {
  windowLabel: string;
  groupId: string | null;
  activeNote: Note;
  tabs: TabSummary[];
  pinned: boolean;
  collapsed: boolean;
  dockEdge: DockEdge | null;
}

export interface MergePreviewPayload {
  active: boolean;
  incomingCount: number;
}

export interface NoteMeta {
  id: string;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
  color: NoteColor;
  pinned: boolean;
  starred?: boolean;
  mcpVisible?: boolean;
  collapsed: boolean;
  visible: boolean;
  dockEdge?: DockEdge | null;
  foldedHeadings?: string[];
  createdAt: string;
  updatedAt: string;
}

export interface Note {
  meta: NoteMeta;
  content: string;
}

export interface NoteUpdatedPayload {
  noteId: string;
  title: string;
  content?: string;
  source?: string;
}

export interface CreateNoteInput {
  title?: string;
  content?: string;
  color?: NoteColor;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  pinned?: boolean;
  starred?: boolean;
  mcpVisible?: boolean;
  dockEdge?: DockEdge | null;
  anchorNoteId?: string;
}

export interface NotePatch {
  content?: string;
  color?: NoteColor;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  pinned?: boolean;
  starred?: boolean;
  mcpVisible?: boolean;
  collapsed?: boolean;
  visible?: boolean;
  foldedHeadings?: string[];
}

export interface NoteTheme {
  label: string;
  isDark: boolean;
  bg: string;
  headerBg: string;
  border: string;
  text: string;
  muted: string;
  swatch: string;
  accent: string;
  edgeColor: string;
}

export const NOTE_THEMES: Record<NoteColor, NoteTheme> = {
  yellow: {
    label: "Cream",
    isDark: false,
    bg: "#FCF6CE",
    headerBg: "#F5EDC0",
    border: "#E7DDB0",
    text: "#23201A",
    muted: "#7A725A",
    swatch: "#F3E6AC",
    accent: "#E8844E",
    edgeColor: "#F5EDC0",
  },
  pink: {
    label: "Blush",
    isDark: false,
    bg: "#FCE4EC",
    headerBg: "#F8CEDD",
    border: "#ECB0C6",
    text: "#2E1A22",
    muted: "#825566",
    swatch: "#F2A7C2",
    accent: "#DB2777",
    edgeColor: "#F8CEDD",
  },
  mint: {
    label: "Mint",
    isDark: false,
    bg: "#E0F5EA",
    headerBg: "#C9EBD9",
    border: "#A3D9BE",
    text: "#182B21",
    muted: "#4E7863",
    swatch: "#8FD6B2",
    accent: "#059669",
    edgeColor: "#C9EBD9",
  },
  sky: {
    label: "Sky",
    isDark: false,
    bg: "#E1F2FE",
    headerBg: "#CAE5FC",
    border: "#A2CFF7",
    text: "#172533",
    muted: "#4F6F8C",
    swatch: "#8DC4F4",
    accent: "#0284C7",
    edgeColor: "#CAE5FC",
  },
  lavender: {
    label: "Lavender",
    isDark: false,
    bg: "#EFE7FE",
    headerBg: "#E1D3FC",
    border: "#C6B0F5",
    text: "#231B33",
    muted: "#6B5A8C",
    swatch: "#BBA2F2",
    accent: "#7C3AED",
    edgeColor: "#E1D3FC",
  },
  graphite: {
    label: "Graphite",
    isDark: true,
    bg: "#26282C",
    headerBg: "#1F2125",
    border: "#3A3D44",
    text: "#ECEEF2",
    muted: "#9AA0AB",
    swatch: "#3E424B",
    accent: "#60A5FA",
    edgeColor: "#1F2125",
  },
};

export const NOTE_COLORS: NoteColor[] = [
  "yellow",
  "pink",
  "mint",
  "sky",
  "lavender",
  "graphite",
];
