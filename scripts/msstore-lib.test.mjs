import { describe, expect, it } from "vitest";
import {
  MSSTORE_LIMITS,
  applyListingConfigToSubmission,
  applyReleaseNotesToSubmission,
  cleanMarkdownForStore,
  extractListingDraftFromSubmission,
  extractLocaleReleaseNotes,
  normalizeFileUploadUrl,
  pickReleaseNotesForLocale,
  sanitizeSubmissionForPut,
  truncateSafely,
  validateStoreListingConfig,
} from "./msstore-lib.mjs";

const SAMPLE_BILINGUAL_RELEASE = `> [简体中文](#简体中文) | [English](#english)\r\n\r\n# 简体中文\r\n\r\nDayNote v0.2.2 带来**独立 Markdown 文档模式**与 \`.md\` 文件关联。\r\n\r\n## 更新亮点\r\n\r\n- **独立文档模式**：直接打开任意本地 \`.md\` 文件。\r\n- **未引用图片清理**：一键扫描清理冗余图片，详见 [文档](https://example.com/docs)。\r\n\r\n## 安装与升级方式\r\n- 下载 \`DayNote_0.2.2_x64-setup.exe\` 或运行 \`winget install Daybreaker.DayNote\`。\r\n\r\n---\r\n\r\n# English\r\n\r\nDayNote v0.2.2 introduces **standalone Markdown document mode** and \`.md\` file association.\r\n\r\n## What's New\r\n\r\n- **Standalone document windows**: Open any local \`.md\` file directly.\r\n- **Unreferenced image cleanup**: Scan and remove orphaned images.\r\n\r\n## Install & Upgrade\r\n- Download \`DayNote_0.2.2_x64-setup.exe\` below.\r\n`;

describe("msstore-lib", () => {
  it("splits bilingual release notes, strips markdown and install sections", () => {
    const parsed = extractLocaleReleaseNotes(SAMPLE_BILINGUAL_RELEASE);

    expect(parsed.zh).toContain("DayNote v0.2.2 带来独立 Markdown 文档模式与 .md 文件关联。");
    expect(parsed.zh).toContain("• 独立文档模式：直接打开任意本地 .md 文件。");
    expect(parsed.zh).toContain("详见 文档。");
    expect(parsed.zh).not.toContain("**");
    expect(parsed.zh).not.toContain("`");
    expect(parsed.zh).not.toContain("winget");
    expect(parsed.zh).not.toContain("安装与升级方式");

    expect(parsed.en).toContain(
      "DayNote v0.2.2 introduces standalone Markdown document mode and .md file association."
    );
    expect(parsed.en).toContain("• Standalone document windows: Open any local .md file directly.");
    expect(parsed.en).not.toContain("Install & Upgrade");
    expect(parsed.en).not.toContain("setup.exe");

    expect(pickReleaseNotesForLocale("zh-cn", parsed)).toBe(parsed.zh);
    expect(pickReleaseNotesForLocale("zh-Hans", parsed)).toBe(parsed.zh);
    expect(pickReleaseNotesForLocale("en-us", parsed)).toBe(parsed.en);
    expect(pickReleaseNotesForLocale("ja-jp", parsed)).toBe(parsed.en);
  });

  it("handles single-language and empty release bodies gracefully", () => {
    expect(extractLocaleReleaseNotes("   \n\t ")).toEqual({ zh: "", en: "", fallback: "" });

    const single = extractLocaleReleaseNotes("## Highlights\n- Fixed **tray** bug");
    expect(single.zh).toBe("Highlights\n• Fixed tray bug");
    expect(single.en).toBe("Highlights\n• Fixed tray bug");
  });

  it("truncates safely within 1500 chars without splitting emoji surrogate pairs", () => {
    const emojiLine = `🚀${"a".repeat(10)}`;
    const repeated = Array.from({ length: 200 }, () => emojiLine).join("\n");
    const cleaned = cleanMarkdownForStore(repeated, MSSTORE_LIMITS.releaseNotes);
    expect(cleaned.length).toBeLessThanOrEqual(MSSTORE_LIMITS.releaseNotes);
    expect(cleaned.endsWith("…")).toBe(true);

    // Explicitly test surrogate boundary: 4 'a' + 1 surrogate pair ('🚀' = 2 code units)
    const truncated = truncateSafely("aaaa🚀bbbb", 6);
    expect(truncated.length).toBeLessThanOrEqual(6);
    expect(truncated).toBe("aaaa…");
  });

  it("sanitizes read-only fields before PUT while keeping packages intact", () => {
    const raw = {
      id: "1152921504621230023",
      status: "PendingCommit",
      statusDetails: { errors: [] },
      fileUploadUrl: "https://blob.example/upload?sig=a+b",
      friendlyName: "Submission 4",
      pricing: { priceId: "Free", isAdvancedPricingModel: false },
      applicationPackages: [
        {
          fileName: "DayNote_0.2.2_x64.msix",
          fileStatus: "Uploaded",
          minimumDirectXVersion: "None",
          minimumSystemRam: "None",
        },
      ],
      listings: {
        "zh-cn": { baseListing: { description: "zh", releaseNotes: "old zh" } },
        "en-us": { baseListing: { description: "en", releaseNotes: "old en" } },
      },
    };

    const sanitized = sanitizeSubmissionForPut(raw);
    expect(sanitized.id).toBeUndefined();
    expect(sanitized.status).toBeUndefined();
    expect(sanitized.fileUploadUrl).toBeUndefined();
    expect(sanitized.pricing.isAdvancedPricingModel).toBeUndefined();
    expect(sanitized.pricing.priceId).toBe("Free");
    expect(sanitized.applicationPackages).toHaveLength(1);

    const parsed = extractLocaleReleaseNotes(SAMPLE_BILINGUAL_RELEASE);
    const { submission, updatedLocales } = applyReleaseNotesToSubmission(raw, parsed);
    expect(updatedLocales.map((l) => l.locale)).toEqual(["zh-cn", "en-us"]);
    expect(submission.listings["zh-cn"].baseListing.releaseNotes).toBe(parsed.zh);
    expect(submission.listings["en-us"].baseListing.releaseNotes).toBe(parsed.en);
  });

  it("normalizes '+' to '%2B' in fileUploadUrl", () => {
    expect(normalizeFileUploadUrl("https://blob.example/x?sig=abc+def+123")).toBe(
      "https://blob.example/x?sig=abc%2Bdef%2B123"
    );
  });

  it("validates Store listing limits accurately", () => {
    const invalid = {
      notesForCertification: "x".repeat(2001),
      listings: {
        "en-US": {
          description: "",
          shortDescription: "y".repeat(300),
          features: Array.from({ length: 21 }, (_, i) => `Feature ${i}`),
          keywords: ["one two three four", "five six seven eight", "a".repeat(41)],
          screenshots: [{ file: "../escape.png" }],
        },
      },
    };

    const { errors, warnings } = validateStoreListingConfig(invalid, {
      syncText: true,
      syncScreenshots: true,
    });
    expect(errors.some((e) => e.includes("notesForCertification"))).toBe(true);
    expect(errors.some((e) => e.includes("description"))).toBe(true);
    expect(errors.some((e) => e.includes("features exceeds 20"))).toBe(true);
    expect(errors.some((e) => e.includes("keywords[2] exceeds 40"))).toBe(true);
    expect(errors.some((e) => e.includes("safe relative path"))).toBe(true);
    expect(warnings.some((w) => w.includes("shortDescription"))).toBe(true);
  });

  it("patches text & screenshots case-insensitively while preserving non-Screenshot assets", () => {
    const onlineSubmission = {
      id: "sub-1",
      status: "PendingCommit",
      fileUploadUrl: "https://blob.example/sas?sig=1+2",
      notesForCertification: "old cert",
      listings: {
        "zh-cn": {
          baseListing: {
            description: "old zh desc",
            images: [
              { id: "logo-1", fileName: "logo.png", fileStatus: "Uploaded", imageType: "Icon" },
              {
                id: "shot-1",
                fileName: "old-shot.png",
                fileStatus: "Uploaded",
                imageType: "Screenshot",
              },
            ],
          },
        },
        "en-us": {
          baseListing: {
            description: "old en desc",
            images: [
              {
                id: "en-shot-1",
                fileName: "en-old.png",
                fileStatus: "Uploaded",
                imageType: "Screenshot",
              },
            ],
          },
        },
      },
    };

    const config = {
      notesForCertification: "Desktop local-first sticky notes app.",
      listings: {
        "zh-CN": {
          description: "新的中文描述",
          shortDescription: "轻量本地 Markdown 浮窗便签",
          features: ["实时预览", "多浮窗贴边"],
          keywords: ["便签", "Markdown"],
          screenshots: [{ file: "screenshots/zh-cn/01-main.png", description: "主界面" }],
        },
        "en-US": {
          description: "New English description",
          screenshots: [],
        },
      },
    };

    const result = applyListingConfigToSubmission(onlineSubmission, config, {
      syncText: true,
      syncScreenshots: true,
    });

    // Preserves API lowercase keys
    expect(Object.keys(result.submission.listings)).toEqual(["zh-cn", "en-us"]);
    expect(result.submission.notesForCertification).toBe("Desktop local-first sticky notes app.");
    expect(result.submission.listings["zh-cn"].baseListing.description).toBe("新的中文描述");

    // Preserves non-Screenshot Icon, marks old Screenshot PendingDelete, adds new PendingUpload
    const zhImages = result.submission.listings["zh-cn"].baseListing.images;
    expect(zhImages).toEqual([
      { id: "logo-1", fileName: "logo.png", fileStatus: "Uploaded", imageType: "Icon" },
      {
        id: "shot-1",
        fileName: "old-shot.png",
        fileStatus: "PendingDelete",
        imageType: "Screenshot",
      },
      {
        fileName: "screenshots/zh-cn/01-main.png",
        fileStatus: "PendingUpload",
        imageType: "Screenshot",
        description: "主界面",
      },
    ]);

    // Skips en-us screenshots because configured list is empty (does NOT wipe online screenshots)
    expect(result.submission.listings["en-us"].baseListing.images).toEqual([
      {
        id: "en-shot-1",
        fileName: "en-old.png",
        fileStatus: "Uploaded",
        imageType: "Screenshot",
      },
    ]);
    expect(result.filesToZip).toEqual(["screenshots/zh-cn/01-main.png"]);
    expect(result.warnings.some((w) => w.includes('Locale "en-us"'))).toBe(true);
  });

  it("exports an allowlisted baseline draft without sensitive submission fields", () => {
    const draft = extractListingDraftFromSubmission({
      id: "secret-sub-id",
      fileUploadUrl: "https://blob.example/secret-sas",
      pricing: { priceId: "Free" },
      notesForCertification: "No account required.",
      listings: {
        "zh-cn": {
          baseListing: {
            description: "DayNote 中文介绍",
            shortDescription: "本地浮窗便签",
            features: ["纯净 Markdown"],
            keywords: ["便签"],
            releaseNotes: "v0.2.2",
            images: [
              { id: "1", fileName: "s1.png", fileStatus: "Uploaded", imageType: "Screenshot", description: "桌面" },
              { id: "2", fileName: "icon.png", fileStatus: "Uploaded", imageType: "Icon" },
            ],
          },
        },
      },
    });

    expect(draft.fileUploadUrl).toBeUndefined();
    expect(draft.pricing).toBeUndefined();
    expect(draft.notesForCertification).toBe("No account required.");
    expect(draft.listings["zh-cn"].description).toBe("DayNote 中文介绍");
    expect(draft.listings["zh-cn"].screenshots).toEqual([]);
    expect(draft.listings["zh-cn"]._onlineScreenshotsReference).toEqual([
      { fileName: "s1.png", description: "桌面" },
    ]);
  });
});
