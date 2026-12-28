import { describe, expect, it } from "vitest";
import { selectLocalizedReleaseNotes } from "./releaseNotes";

describe("selectLocalizedReleaseNotes", () => {
  const bilingualHeadingBody = `> [简体中文](#简体中文) | [English](#english)

# 简体中文

### 新特性
- **桌面端内升级 Pro**：支持支付宝扫码支付
- 新增每 6 小时后台静默检查更新

### 安装与升级方式
- 使用 \`winget install Daybreaker.DayNote\`

---

# English

### New Features
- **In-app Pro upgrade**: supports desktop checkout
- Added 6-hour background update checks

### Install & Upgrade
- Run \`winget install Daybreaker.DayNote\`
`;

  it("extracts Chinese section when locale is zh-CN and strips install footer", () => {
    const zh = selectLocalizedReleaseNotes(bilingualHeadingBody, "zh-CN");
    expect(zh).toContain("桌面端内升级 Pro：支持支付宝扫码支付");
    expect(zh).toContain("• 新增每 6 小时后台静默检查更新");
    expect(zh).not.toContain("In-app Pro upgrade");
    expect(zh).not.toContain("winget install");
    expect(zh).not.toContain("[简体中文]");
  });

  it("extracts English section when locale is en and strips install footer", () => {
    const en = selectLocalizedReleaseNotes(bilingualHeadingBody, "en");
    expect(en).toContain("In-app Pro upgrade: supports desktop checkout");
    expect(en).toContain("• Added 6-hour background update checks");
    expect(en).not.toContain("桌面端内升级");
    expect(en).not.toContain("winget install");
  });

  it("supports English-first bilingual headings as well", () => {
    const reversed = `## English

- Fixed red dot clipping

## 中文

- 修复红点裁切问题
`;
    expect(selectLocalizedReleaseNotes(reversed, "en")).toBe(
      "• Fixed red dot clipping"
    );
    expect(selectLocalizedReleaseNotes(reversed, "zh-CN")).toBe(
      "• 修复红点裁切问题"
    );
  });

  it("heuristically splits bilingual notes separated by horizontal rule without headings", () => {
    const hrBilingual = `本次更新重点优化体验：
- 新增头像本地缓存，弱网加载不再闪白
- 优化自动更新巡检与后台下载能力

---

Highlights in this release:
- Added local avatar cache to prevent slow-network white flashes
- Improved periodic update checks and background downloads
`;
    const zh = selectLocalizedReleaseNotes(hrBilingual, "zh-CN");
    const en = selectLocalizedReleaseNotes(hrBilingual, "en");
    expect(zh).toContain("新增头像本地缓存");
    expect(zh).not.toContain("Highlights in this release");
    expect(en).toContain("Added local avatar cache");
    expect(en).not.toContain("新增头像本地缓存");
  });

  it("returns cleaned full body when release notes are monolingual", () => {
    const mono = `### Fixes\n- Fixed **tray** sync icon`;
    expect(selectLocalizedReleaseNotes(mono, "zh-CN")).toBe(
      "Fixes\n• Fixed tray sync icon"
    );
    expect(selectLocalizedReleaseNotes(mono, "en")).toBe(
      "Fixes\n• Fixed tray sync icon"
    );
  });

  it("returns empty string for blank or null input", () => {
    expect(selectLocalizedReleaseNotes(null, "zh-CN")).toBe("");
    expect(selectLocalizedReleaseNotes("   ", "en")).toBe("");
  });
});
