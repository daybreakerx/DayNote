import { useSyncExternalStore } from "react";
import type { EditorLabels } from "@daybreakerx/markdown-editor";
import type { NoteColor } from "../../types/note";
import { settingsBridge } from "../bridge";
import { en } from "./en";
import type { AppLanguage, ResolvedLocale, TranslationParams } from "./types";
import { zhCN, type TranslationKey } from "./zh-CN";

export type { AppLanguage, ResolvedLocale, TranslationParams } from "./types";
export type { TranslationKey } from "./zh-CN";

const DICTIONARIES: Record<ResolvedLocale, Record<TranslationKey, string>> = {
  "zh-CN": zhCN,
  en,
};

export function detectBrowserLocale(): ResolvedLocale {
  if (typeof navigator !== "undefined") {
    const lang = (navigator.language || "").toLowerCase();
    if (lang.startsWith("zh")) return "zh-CN";
    if (lang.length > 0) return "en";
  }
  return "zh-CN";
}

export function resolveLocale(
  language: AppLanguage,
  systemLocale: ResolvedLocale = detectBrowserLocale()
): ResolvedLocale {
  if (language === "zh-CN") return "zh-CN";
  if (language === "en") return "en";
  return systemLocale;
}

function detectBootstrapLocale(): ResolvedLocale | null {
  if (typeof window === "undefined") return null;
  const win = window as unknown as {
    __DAYNOTE_RESOLVED_LANG__?: unknown;
    __DAYNOTE_BOOTSTRAP__?: { resolvedLanguage?: unknown };
  };
  const candidate =
    win.__DAYNOTE_RESOLVED_LANG__ ??
    win.__DAYNOTE_BOOTSTRAP__?.resolvedLanguage;
  if (candidate === "zh-CN" || candidate === "en") {
    return candidate;
  }
  return null;
}

let currentLocale: ResolvedLocale =
  detectBootstrapLocale() ?? detectBrowserLocale();
let initialized = false;
const listeners = new Set<() => void>();

function applyDocumentLang(locale: ResolvedLocale): void {
  if (typeof document !== "undefined" && document.documentElement) {
    document.documentElement.lang = locale;
  }
}

export function getLocale(): ResolvedLocale {
  return currentLocale;
}

export function setLocale(next: ResolvedLocale): void {
  if (currentLocale === next) {
    applyDocumentLang(next);
    return;
  }
  currentLocale = next;
  applyDocumentLang(next);
  for (const listener of listeners) {
    listener();
  }
}

function ensureInitialized(): void {
  if (initialized) return;
  initialized = true;
  applyDocumentLang(currentLocale);
  if (typeof window === "undefined") return;

  settingsBridge
    .getSettings()
    .then((snapshot) => {
      if (snapshot?.resolvedLanguage) {
        setLocale(snapshot.resolvedLanguage);
      } else if (snapshot?.language) {
        setLocale(resolveLocale(snapshot.language));
      }
    })
    .catch(() => {
      // Fall back to detected browser locale if settings aren't ready yet.
    });

  settingsBridge
    .subscribeSettingsChanged((snapshot) => {
      if (snapshot?.resolvedLanguage) {
        setLocale(snapshot.resolvedLanguage);
      } else if (snapshot?.language) {
        setLocale(resolveLocale(snapshot.language));
      }
    })
    .catch(() => {});
}

function subscribe(listener: () => void): () => void {
  ensureInitialized();
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function translate(
  locale: ResolvedLocale,
  key: TranslationKey,
  params?: TranslationParams
): string {
  const dict = DICTIONARIES[locale] ?? zhCN;
  let template = dict[key] ?? zhCN[key] ?? key;
  if (!params) return template;
  for (const [paramKey, value] of Object.entries(params)) {
    template = template.replaceAll(`{{${paramKey}}}`, String(value));
  }
  return template;
}

export function t(key: TranslationKey, params?: TranslationParams): string {
  return translate(currentLocale, key, params);
}

type TranslateFn = (key: TranslationKey, params?: TranslationParams) => string;

const T_BY_LOCALE: Record<ResolvedLocale, TranslateFn> = {
  "zh-CN": (key, params) => translate("zh-CN", key, params),
  en: (key, params) => translate("en", key, params),
};

export function useI18n(): {
  locale: ResolvedLocale;
  t: TranslateFn;
} {
  const locale = useSyncExternalStore(subscribe, getLocale, getLocale);
  return {
    locale,
    t: T_BY_LOCALE[locale],
  };
}

export function getNoteColorLabel(
  color: NoteColor,
  locale: ResolvedLocale = currentLocale
): string {
  return translate(locale, `color.${color}` as TranslationKey);
}

export function getEditorLabels(
  locale: ResolvedLocale = currentLocale
): EditorLabels {
  return {
    placeholder: translate(locale, "editor.placeholder"),
    frontmatterTitle: translate(locale, "editor.frontmatterTitle"),
    frontmatterEditHint: translate(locale, "editor.frontmatterEditHint"),
    imageLoading: translate(locale, "editor.imageLoading"),
    imageError: translate(locale, "editor.imageError"),
    imageUploading: translate(locale, "editor.imageUploading"),
    taskTodoAria: translate(locale, "editor.taskTodoAria"),
    taskDoneAria: translate(locale, "editor.taskDoneAria"),
    hrAria: translate(locale, "editor.hrAria"),
    foldHeadingAria: translate(locale, "editor.foldHeadingAria"),
    unfoldHeadingAria: translate(locale, "editor.unfoldHeadingAria"),
    wikilinkListAria: translate(locale, "editor.wikilinkListAria"),
    wikilinkCreatePrefix: translate(locale, "editor.wikilinkCreatePrefix"),
    todoFabTooltip: translate(locale, "editor.todoFabTooltip"),
    copyCode: translate(locale, "editor.copyCode"),
    copiedCode: translate(locale, "editor.copiedCode"),
    mermaidLoading: translate(locale, "editor.mermaidLoading"),
    mermaidError: translate(locale, "editor.mermaidError"),
    mermaidEditHint: translate(locale, "editor.mermaidEditHint"),
    tableEditHint: translate(locale, "editor.tableEditHint"),
    mathError: translate(locale, "editor.mathError"),
    calloutToggleAria: translate(locale, "editor.calloutToggleAria"),
    footnotesTitle: translate(locale, "editor.footnotesTitle"),
    footnoteBackAria: translate(locale, "editor.footnoteBackAria"),
  };
}
