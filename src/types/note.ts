export type NoteColor =
  | "yellow"
  | "pink"
  | "mint"
  | "sky"
  | "lavender"
  | "graphite";

export interface NoteMeta {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
  color: NoteColor;
  pinned: boolean;
  collapsed: boolean;
  visible: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface Note {
  meta: NoteMeta;
  content: string;
}

export interface CreateNoteInput {
  content?: string;
  color?: NoteColor;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  pinned?: boolean;
}

export interface NotePatch {
  content?: string;
  color?: NoteColor;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  pinned?: boolean;
  collapsed?: boolean;
  visible?: boolean;
}

export interface NoteTheme {
  label: string;
  bg: string;
  headerBg: string;
  border: string;
  text: string;
  muted: string;
  swatch: string;
}

export const NOTE_THEMES: Record<NoteColor, NoteTheme> = {
  yellow: {
    label: "暖黄",
    bg: "#FEF7C3",
    headerBg: "#FBEAA0",
    border: "#ECD374",
    text: "#2B2616",
    muted: "#7A6D42",
    swatch: "#F7D96B",
  },
  pink: {
    label: "樱粉",
    bg: "#FCE4EC",
    headerBg: "#F8CEDD",
    border: "#ECB0C6",
    text: "#2E1A22",
    muted: "#825566",
    swatch: "#F2A7C2",
  },
  mint: {
    label: "薄荷",
    bg: "#E0F5EA",
    headerBg: "#C9EBD9",
    border: "#A3D9BE",
    text: "#182B21",
    muted: "#4E7863",
    swatch: "#8FD6B2",
  },
  sky: {
    label: "晴蓝",
    bg: "#E1F2FE",
    headerBg: "#CAE5FC",
    border: "#A2CFF7",
    text: "#172533",
    muted: "#4F6F8C",
    swatch: "#8DC4F4",
  },
  lavender: {
    label: "淡紫",
    bg: "#EFE7FE",
    headerBg: "#E1D3FC",
    border: "#C6B0F5",
    text: "#231B33",
    muted: "#6B5A8C",
    swatch: "#BBA2F2",
  },
  graphite: {
    label: "深灰",
    bg: "#26282C",
    headerBg: "#1F2125",
    border: "#3A3D44",
    text: "#ECEEF2",
    muted: "#9AA0AB",
    swatch: "#3E424B",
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
