import type { Extension } from "@codemirror/state";
import { type EditorView, ViewPlugin } from "@codemirror/view";
import type { CSSProperties } from "react";

export const DOC_THEME = {
  bg: "#FDFCF8",
  headerBg: "#F5F2E9",
  border: "#E6E0D0",
  borderStrong: "#D6CEB8",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A59D86",
  accent: "#E8844E",
} as const;

export const DOC_EDITOR_VARS = {
  "--dn-bg": DOC_THEME.bg,
  "--dn-text": DOC_THEME.text,
  "--dn-muted": DOC_THEME.muted,
  "--dn-accent": DOC_THEME.accent,
  "--dn-border": DOC_THEME.border,
  "--dn-code-bg": "rgba(35, 32, 26, 0.065)",
  "--dn-quote-border": "rgba(35, 32, 26, 0.22)",
  "--dn-highlight-bg": "rgba(250, 204, 21, 0.42)",
} as CSSProperties;

export const DOC_HORIZONTAL_PADDING = 64;

export function readQueryDocWindowLabel(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("docWindowLabel");
}

export function createViewCaptureExtension(sink: { current: EditorView | null }): Extension {
  return ViewPlugin.define((view) => {
    sink.current = view;
    return {
      destroy() {
        if (sink.current === view) sink.current = null;
      },
    };
  });
}

export function resolveRelativeMarkdownPath(parentDir: string, href: string): string | null {
  const trimmed = href.trim();
  if (!trimmed || /^[a-z][a-z0-9+.-]*:/i.test(trimmed)) return null;
  const clean = trimmed.split(/[?#]/)[0];
  if (!/\.(md|markdown)$/i.test(clean)) return null;
  if (!parentDir) return clean;
  const sep = parentDir.includes("\\") ? "\\" : "/";
  const normalizedHref = clean.replace(/[\\/]+/g, sep).replace(/^\.[\\/]/, "");
  return `${parentDir.replace(/[\\/]+$/, "")}${sep}${normalizedHref}`;
}
