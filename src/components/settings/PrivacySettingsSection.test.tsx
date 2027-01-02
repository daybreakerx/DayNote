import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { setLocale } from "../../lib/i18n";
import type { SettingsSnapshot } from "../../types/settings";
import { PrivacySettingsSection } from "./PrivacySettingsSection";

function makeSettings(telemetryEnabled: boolean): SettingsSnapshot {
  return {
    notesDir: "C:/notes",
    defaultNotesDir: "C:/notes",
    isCustomNotesDir: false,
    envOverrideDir: null,
    autostartEnabled: false,
    autostartSupported: true,
    autostartMode: "registry",
    autostartNote: null,
    shortcuts: {
      newNote: "CommandOrControl+Alt+N",
      showAll: "CommandOrControl+Alt+S",
      hideAll: null,
      cheatSheet: "CommandOrControl+Alt+Slash",
    },
    shortcutStatus: {
      newNoteConflict: null,
      showAllConflict: null,
      hideAllConflict: null,
      cheatSheetConflict: null,
    },
    dockHideMode: "strip",
    dockStripWidth: 10,
    dockPeekWidth: 4,
    dockHandleLength: 52,
    defaultNoteColor: "yellow",
    newNoteMode: "window",
    documentContentWidth: 768,
    noteFontSize: 14,
    documentFontSize: 14,
    language: "zh-CN",
    resolvedLanguage: "zh-CN",
    autoCheckUpdates: true,
    autoDownloadUpdates: false,
    notifiedUpdateVersion: null,
    skippedUpdateVersion: null,
    welcomeCloudGuideDismissed: true,
    telemetryEnabled,
  };
}

describe("PrivacySettingsSection", () => {
  it("renders switch state, collected/never-collected disclosure, privacy link, and zero native title= in zh-CN & en", () => {
    setLocale("zh-CN");
    const zhHtml = renderToStaticMarkup(
      <PrivacySettingsSection
        settings={makeSettings(true)}
        onSettingsChange={() => {}}
      />
    );
    expect(zhHtml).toContain('role="switch"');
    expect(zhHtml).toContain('aria-checked="true"');
    expect(zhHtml).toContain("隐私与诊断");
    expect(zhHtml).toContain("绝不采集：");
    expect(zhHtml).toContain("查看隐私策略");
    expect(zhHtml).not.toMatch(/\btitle=/);

    setLocale("en");
    const enHtml = renderToStaticMarkup(
      <PrivacySettingsSection
        settings={makeSettings(false)}
        onSettingsChange={() => {}}
      />
    );
    expect(enHtml).toContain('aria-checked="false"');
    expect(enHtml).toContain("Privacy &amp; Diagnostics");
    expect(enHtml).toContain("Never collected:");
    expect(enHtml).toContain("Read Privacy Policy");
    expect(enHtml).not.toMatch(/\btitle=/);

    setLocale("zh-CN");
  });
});
