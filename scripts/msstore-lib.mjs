import path from "node:path";

export const MSSTORE_LIMITS = {
  description: 10000,
  shortDescription: 1000,
  shortDescriptionRecommended: 270,
  releaseNotes: 1500,
  maxFeatures: 20,
  featureLength: 200,
  maxKeywords: 7,
  keywordLength: 40,
  maxKeywordWords: 21,
  notesForCertification: 2000,
};

const READ_ONLY_SUBMISSION_KEYS = [
  "id",
  "status",
  "statusDetails",
  "fileUploadUrl",
  "friendlyName",
];

/**
 * Truncate text safely to `maxCodeUnits` UTF-16 code units without splitting
 * emoji / surrogate pairs, preferring a newline boundary when reasonable.
 */
export function truncateSafely(text, maxCodeUnits, suffix = "…") {
  if (typeof text !== "string" || text.length <= maxCodeUnits) {
    return text ?? "";
  }
  const budget = Math.max(0, maxCodeUnits - suffix.length);
  if (budget === 0) {
    return suffix.slice(0, maxCodeUnits);
  }

  let cut = budget;
  // Avoid splitting a UTF-16 surrogate pair
  const lastCode = text.charCodeAt(cut - 1);
  if (lastCode >= 0xd800 && lastCode <= 0xdbff) {
    cut -= 1;
  }

  const slice = text.slice(0, cut);
  const lastNewline = slice.lastIndexOf("\n");
  if (lastNewline >= Math.floor(budget * 0.65)) {
    return `${slice.slice(0, lastNewline).trimEnd()}\n${suffix}`;
  }
  return `${slice.trimEnd()}${suffix}`;
}

/**
 * Clean Markdown into concise plain text suitable for Microsoft Store
 * "What's new in this version" (`releaseNotes`), optionally removing
 * external-installer download sections that are irrelevant on Store.
 */
export function cleanMarkdownForStore(markdown, maxLength = MSSTORE_LIMITS.releaseNotes) {
  if (typeof markdown !== "string") {
    return "";
  }

  let text = markdown.replace(/\r\n?/g, "\n").trim();
  if (!text) {
    return "";
  }

  // Drop top language-switcher blockquotes such as:
  // > [简体中文](#简体中文) | [English](#english)
  text = text.replace(/^>\s*\[[^\]]+\]\(#[^)]+\)(?:\s*\|\s*\[[^\]]+\]\(#[^)]+\))*\s*\n*/i, "");

  // Drop trailing "安装与升级方式" / "Install & Upgrade" section (mentions .exe/winget/Scoop)
  text = text.replace(
    /\n#{2,3}\s*(?:安装与升级方式|安装方式|下载与安装|Install\s*&\s*Upgrade|Installation|Download\s*&\s*Install)(?:\s|$)[\s\S]*$/i,
    ""
  );

  // Remove HTML comments and standalone horizontal rules
  text = text.replace(/<!--[\s\S]*?-->/g, "");
  text = text.replace(/^\s*(?:---+|\*\*\*+|___+)\s*$/gm, "");

  // Convert fenced code blocks to plain indented text (drop fence markers)
  text = text.replace(/```[^\n]*\n([\s\S]*?)```/g, "$1");

  // Convert markdown images ![alt](url) -> alt, links [label](url) -> label
  text = text.replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1");
  text = text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1");

  // Process line by line for headings, bullets, blockquotes, inline formatting
  const lines = text.split("\n").map((rawLine) => {
    let line = rawLine.trimEnd();
    // Strip heading markers
    line = line.replace(/^#{1,6}\s+/, "");
    // Strip blockquote prefix
    line = line.replace(/^>\s?/, "");
    // Normalize unordered list markers to clean bullet
    line = line.replace(/^(\s*)[-*+]\s+/, "$1• ");
    // Strip bold/italic/strikethrough/inline code markers
    line = line.replace(/\*\*([^*\n]+)\*\*/g, "$1");
    line = line.replace(/__([^_\n]+)__/g, "$1");
    line = line.replace(/\*([^*\n]+)\*/g, "$1");
    line = line.replace(/~~([^~\n]+)~~/g, "$1");
    line = line.replace(/`([^`\n]+)`/g, "$1");
    return line.trimEnd();
  });

  // Collapse 3+ consecutive newlines into 2
  const normalized = lines
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  return truncateSafely(normalized, maxLength);
}

/**
 * Parse a bilingual (or single-language) GitHub Release body into cleaned
 * Chinese and English Store release notes.
 */
export function extractLocaleReleaseNotes(markdownBody, maxLength = MSSTORE_LIMITS.releaseNotes) {
  if (typeof markdownBody !== "string" || !markdownBody.trim()) {
    return { zh: "", en: "", fallback: "" };
  }

  const normalized = markdownBody.replace(/\r\n?/g, "\n");
  const zhHeadingMatch = /^#\s*(?:简体中文|中文)\s*$/m.exec(normalized);
  const enHeadingMatch = /^#\s*English\s*$/im.exec(normalized);

  if (zhHeadingMatch && enHeadingMatch) {
    const zhStart = zhHeadingMatch.index + zhHeadingMatch[0].length;
    const enStart = enHeadingMatch.index + enHeadingMatch[0].length;

    let zhRaw = "";
    let enRaw = "";

    if (zhHeadingMatch.index < enHeadingMatch.index) {
      zhRaw = normalized.slice(zhStart, enHeadingMatch.index);
      enRaw = normalized.slice(enStart);
    } else {
      enRaw = normalized.slice(enStart, zhHeadingMatch.index);
      zhRaw = normalized.slice(zhStart);
    }

    const zh = cleanMarkdownForStore(zhRaw, maxLength);
    const en = cleanMarkdownForStore(enRaw, maxLength);
    return { zh, en, fallback: en || zh };
  }

  const cleaned = cleanMarkdownForStore(normalized, maxLength);
  return { zh: cleaned, en: cleaned, fallback: cleaned };
}

/**
 * Pick the matching release notes text for a Microsoft Store listing locale key.
 */
export function pickReleaseNotesForLocale(localeKey, parsedNotes) {
  const lower = String(localeKey || "").toLowerCase();
  if (lower.startsWith("zh")) {
    return parsedNotes.zh || parsedNotes.fallback || "";
  }
  return parsedNotes.en || parsedNotes.fallback || "";
}

/**
 * Find an existing key in `listings` matching `targetLocale` case-insensitively.
 */
export function findListingLocaleKey(listings, targetLocale) {
  if (!listings || typeof listings !== "object") {
    return null;
  }
  const needle = String(targetLocale || "").toLowerCase();
  for (const key of Object.keys(listings)) {
    if (key.toLowerCase() === needle) {
      return key;
    }
  }
  return null;
}

/**
 * Strip server-managed / read-only fields before `PUT .../submissions/{id}`.
 * Preserves `applicationPackages`, `listings`, `pricing` (without read-only flags),
 * `packageDeliveryOptions`, etc.
 */
export function sanitizeSubmissionForPut(submission) {
  const clone = structuredClone(submission);
  for (const key of READ_ONLY_SUBMISSION_KEYS) {
    delete clone[key];
  }
  if (clone.pricing && typeof clone.pricing === "object") {
    delete clone.pricing.isAdvancedPricingModel;
  }
  return clone;
}

/**
 * Normalize Azure Blob SAS `fileUploadUrl` as required by Microsoft's docs
 * (encode literal `+` as `%2B` so SAS signatures are not corrupted).
 */
export function normalizeFileUploadUrl(url) {
  if (typeof url !== "string" || !url.trim()) {
    throw new Error("Submission response is missing fileUploadUrl.");
  }
  return url.replaceAll("+", "%2B");
}

/**
 * Apply cleaned Release Notes to every existing locale in a submission.
 * Returns `{ submission, updatedLocales }`.
 */
export function applyReleaseNotesToSubmission(submission, parsedNotes) {
  const next = sanitizeSubmissionForPut(submission);
  const updatedLocales = [];

  if (!next.listings || typeof next.listings !== "object") {
    return { submission: next, updatedLocales };
  }

  for (const localeKey of Object.keys(next.listings)) {
    const listing = next.listings[localeKey];
    if (!listing || typeof listing !== "object" || !listing.baseListing) {
      continue;
    }
    const notes = pickReleaseNotesForLocale(localeKey, parsedNotes);
    if (!notes) {
      continue;
    }
    listing.baseListing.releaseNotes = notes;
    updatedLocales.push({ locale: localeKey, length: notes.length });
  }

  return { submission: next, updatedLocales };
}

/**
 * Validate `packaging/msix/store-listing/listing.json` against Microsoft Store limits.
 * Returns `{ errors: string[], warnings: string[] }`.
 */
export function validateStoreListingConfig(config, options = {}) {
  const { syncText = true, syncScreenshots = false } = options;
  const errors = [];
  const warnings = [];

  if (!config || typeof config !== "object") {
    return { errors: ["Listing config must be a JSON object."], warnings };
  }

  if (syncText && typeof config.notesForCertification === "string") {
    if (config.notesForCertification.length > MSSTORE_LIMITS.notesForCertification) {
      errors.push(
        `notesForCertification exceeds ${MSSTORE_LIMITS.notesForCertification} chars (${config.notesForCertification.length}).`
      );
    }
  }

  if (!config.listings || typeof config.listings !== "object") {
    errors.push("Listing config must contain a 'listings' object keyed by locale.");
    return { errors, warnings };
  }

  const localeKeys = Object.keys(config.listings);
  if (localeKeys.length === 0) {
    errors.push("Listing config 'listings' must define at least one locale.");
    return { errors, warnings };
  }

  for (const locale of localeKeys) {
    const entry = config.listings[locale];
    if (!entry || typeof entry !== "object") {
      errors.push(`listings.${locale} must be an object.`);
      continue;
    }

    if (syncText) {
      if (entry.description !== undefined) {
        if (typeof entry.description !== "string" || !entry.description.trim()) {
          errors.push(`listings.${locale}.description must be a non-empty string.`);
        } else if (entry.description.length > MSSTORE_LIMITS.description) {
          errors.push(
            `listings.${locale}.description exceeds ${MSSTORE_LIMITS.description} chars (${entry.description.length}).`
          );
        }
      }

      if (entry.shortDescription !== undefined) {
        if (typeof entry.shortDescription !== "string") {
          errors.push(`listings.${locale}.shortDescription must be a string.`);
        } else if (entry.shortDescription.length > MSSTORE_LIMITS.shortDescription) {
          errors.push(
            `listings.${locale}.shortDescription exceeds ${MSSTORE_LIMITS.shortDescription} chars (${entry.shortDescription.length}).`
          );
        } else if (entry.shortDescription.length > MSSTORE_LIMITS.shortDescriptionRecommended) {
          warnings.push(
            `listings.${locale}.shortDescription is ${entry.shortDescription.length} chars (Store recommends <= ${MSSTORE_LIMITS.shortDescriptionRecommended} chars for full visibility).`
          );
        }
      }

      if (entry.releaseNotes !== undefined) {
        if (typeof entry.releaseNotes !== "string") {
          errors.push(`listings.${locale}.releaseNotes must be a string.`);
        } else if (entry.releaseNotes.length > MSSTORE_LIMITS.releaseNotes) {
          errors.push(
            `listings.${locale}.releaseNotes exceeds ${MSSTORE_LIMITS.releaseNotes} chars (${entry.releaseNotes.length}).`
          );
        }
      }

      if (entry.features !== undefined) {
        if (!Array.isArray(entry.features)) {
          errors.push(`listings.${locale}.features must be an array of strings.`);
        } else {
          if (entry.features.length > MSSTORE_LIMITS.maxFeatures) {
            errors.push(
              `listings.${locale}.features exceeds ${MSSTORE_LIMITS.maxFeatures} items (${entry.features.length}).`
            );
          }
          for (const [idx, feat] of entry.features.entries()) {
            if (typeof feat !== "string" || !feat.trim()) {
              errors.push(`listings.${locale}.features[${idx}] must be a non-empty string.`);
            } else if (feat.length > MSSTORE_LIMITS.featureLength) {
              errors.push(
                `listings.${locale}.features[${idx}] exceeds ${MSSTORE_LIMITS.featureLength} chars (${feat.length}).`
              );
            }
          }
        }
      }

      if (entry.keywords !== undefined) {
        if (!Array.isArray(entry.keywords)) {
          errors.push(`listings.${locale}.keywords must be an array of strings.`);
        } else {
          if (entry.keywords.length > MSSTORE_LIMITS.maxKeywords) {
            errors.push(
              `listings.${locale}.keywords exceeds ${MSSTORE_LIMITS.maxKeywords} items (${entry.keywords.length}).`
            );
          }
          const uniqueWords = new Set();
          for (const [idx, kw] of entry.keywords.entries()) {
            if (typeof kw !== "string" || !kw.trim()) {
              errors.push(`listings.${locale}.keywords[${idx}] must be a non-empty string.`);
            } else {
              if (kw.length > MSSTORE_LIMITS.keywordLength) {
                errors.push(
                  `listings.${locale}.keywords[${idx}] exceeds ${MSSTORE_LIMITS.keywordLength} chars (${kw.length}).`
                );
              }
              for (const word of kw.trim().split(/\s+/)) {
                if (word) uniqueWords.add(word.toLowerCase());
              }
            }
          }
          if (uniqueWords.size > MSSTORE_LIMITS.maxKeywordWords) {
            errors.push(
              `listings.${locale}.keywords exceeds ${MSSTORE_LIMITS.maxKeywordWords} unique words (${uniqueWords.size}).`
            );
          }
        }
      }
    }

    if (syncScreenshots && entry.screenshots !== undefined) {
      if (!Array.isArray(entry.screenshots)) {
        errors.push(`listings.${locale}.screenshots must be an array.`);
      } else {
        for (const [idx, item] of entry.screenshots.entries()) {
          if (!item || typeof item !== "object" || typeof item.file !== "string" || !item.file.trim()) {
            errors.push(`listings.${locale}.screenshots[${idx}].file must be a non-empty relative path.`);
          } else if (path.isAbsolute(item.file) || item.file.split(/[/\\]/).includes("..")) {
            errors.push(`listings.${locale}.screenshots[${idx}].file must be a safe relative path without '..'.`);
          }
        }
      }
    }
  }

  return { errors, warnings };
}

/**
 * Apply local `listing.json` text and/or screenshot configuration onto a cloned submission.
 * - Matches existing submission locales case-insensitively (preserving API key casing).
 * - When `syncScreenshots` is true for a locale with non-empty `screenshots`:
 *   preserves all non-`Screenshot` images, marks existing `Screenshot` entries as
 *   `PendingDelete`, and appends new `PendingUpload` entries referencing ZIP-relative paths.
 * - Skips screenshot replacement for locales whose `screenshots` array is empty/absent.
 */
export function applyListingConfigToSubmission(submission, config, options = {}) {
  const { syncText = true, syncScreenshots = false } = options;
  const next = sanitizeSubmissionForPut(submission);
  const filesToZip = [];
  const updatedTextLocales = [];
  const updatedScreenshotLocales = [];
  const warnings = [];

  if (syncText && typeof config.notesForCertification === "string") {
    next.notesForCertification = config.notesForCertification;
  }

  if (!next.listings || typeof next.listings !== "object") {
    throw new Error("Submission JSON does not contain a listings object.");
  }

  const seenZipNames = new Set();

  for (const [configLocale, entry] of Object.entries(config.listings || {})) {
    const apiLocaleKey = findListingLocaleKey(next.listings, configLocale);
    if (!apiLocaleKey) {
      warnings.push(
        `Locale "${configLocale}" is not present in the existing Partner Center submission; skipped (add new locales in Partner Center first).`
      );
      continue;
    }

    const baseListing = next.listings[apiLocaleKey]?.baseListing;
    if (!baseListing || typeof baseListing !== "object") {
      warnings.push(`Locale "${apiLocaleKey}" has no baseListing; skipped.`);
      continue;
    }

    if (syncText) {
      let touched = false;
      if (typeof entry.description === "string") {
        baseListing.description = entry.description;
        touched = true;
      }
      if (typeof entry.shortDescription === "string") {
        baseListing.shortDescription = entry.shortDescription;
        touched = true;
      }
      if (Array.isArray(entry.features)) {
        baseListing.features = [...entry.features];
        touched = true;
      }
      if (Array.isArray(entry.keywords)) {
        baseListing.keywords = [...entry.keywords];
        touched = true;
      }
      if (typeof entry.releaseNotes === "string" && entry.releaseNotes.length > 0) {
        baseListing.releaseNotes = entry.releaseNotes;
        touched = true;
      }
      if (touched) {
        updatedTextLocales.push(apiLocaleKey);
      }
    }

    if (syncScreenshots) {
      const configuredShots = Array.isArray(entry.screenshots) ? entry.screenshots : [];
      if (configuredShots.length === 0) {
        warnings.push(
          `Locale "${apiLocaleKey}" has no local screenshots configured; preserving existing online screenshots.`
        );
        continue;
      }

      const existingImages = Array.isArray(baseListing.images) ? baseListing.images : [];
      const nextImages = [];

      for (const img of existingImages) {
        if (!img || typeof img !== "object") continue;
        if (img.imageType === "Screenshot") {
          nextImages.push({
            ...img,
            fileStatus: "PendingDelete",
          });
        } else {
          // Preserve Store logos, icons, promotional art untouched
          nextImages.push(img);
        }
      }

      for (const shot of configuredShots) {
        const normalizedRelPath = shot.file.replace(/\\/g, "/").replace(/^\.\//, "");
        const imageType = shot.imageType || "Screenshot";
        const newImage = {
          fileName: normalizedRelPath,
          fileStatus: "PendingUpload",
          imageType,
        };
        if (typeof shot.description === "string" && shot.description.trim()) {
          newImage.description = shot.description.trim();
        }
        nextImages.push(newImage);

        if (!seenZipNames.has(normalizedRelPath)) {
          seenZipNames.add(normalizedRelPath);
          filesToZip.push(normalizedRelPath);
        }
      }

      baseListing.images = nextImages;
      updatedScreenshotLocales.push({
        locale: apiLocaleKey,
        count: configuredShots.length,
      });
    }
  }

  return {
    submission: next,
    filesToZip,
    updatedTextLocales,
    updatedScreenshotLocales,
    warnings,
  };
}

/**
 * Extract a clean, allowlisted baseline `listing.json` from an online submission.
 * Deliberately excludes sensitive or server-managed fields (`fileUploadUrl`,
 * `pricing`, `statusDetails`, `applicationPackages`, etc.).
 */
export function extractListingDraftFromSubmission(submission) {
  const listings = {};

  for (const [localeKey, listing] of Object.entries(submission?.listings || {})) {
    const base = listing?.baseListing;
    if (!base || typeof base !== "object") continue;

    const onlineScreenshots = Array.isArray(base.images)
      ? base.images
          .filter((img) => img && img.imageType === "Screenshot" && img.fileStatus !== "PendingDelete")
          .map((img) => ({
            fileName: img.fileName || "",
            description: img.description || "",
          }))
      : [];

    const entry = {
      description: base.description || "",
      shortDescription: base.shortDescription || "",
      features: Array.isArray(base.features) ? [...base.features] : [],
      keywords: Array.isArray(base.keywords) ? [...base.keywords] : [],
      releaseNotes: base.releaseNotes || "",
      screenshots: [],
    };

    if (onlineScreenshots.length > 0) {
      entry._onlineScreenshotsReference = onlineScreenshots;
    }

    listings[localeKey] = entry;
  }

  return {
    $schemaVersion: 1,
    notesForCertification: submission?.notesForCertification || "",
    listings,
  };
}
