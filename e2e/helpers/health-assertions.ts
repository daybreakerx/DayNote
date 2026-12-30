import fs from "node:fs";
import path from "node:path";
import { expect, type Page, type TestInfo } from "@playwright/test";

export interface PageHealthMonitor {
  pageErrors: string[];
  consoleErrors: string[];
  failedAssetResponses: string[];
}

export interface HealthAssertionOptions {
  /** Optional CSS selector for the inner framed window container to verify no horizontal overflow. */
  frameSelector?: string;
  /** Optional list of console error substrings explicitly allowed in browser mock mode. */
  ignoreConsolePatterns?: RegExp[];
}

const RAW_I18N_KEY_PATTERN =
  /\b(?:app|common|settings|tray|note|document|updater|recovery|cheatsheet|sync|account|mcp|billing)\.[a-z][a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)+\b/g;

export function attachHealthMonitor(page: Page): PageHealthMonitor {
  const monitor: PageHealthMonitor = {
    pageErrors: [],
    consoleErrors: [],
    failedAssetResponses: [],
  };

  page.on("pageerror", (error) => {
    monitor.pageErrors.push(error.message || String(error));
  });

  page.on("console", (msg) => {
    if (msg.type() === "error") {
      monitor.consoleErrors.push(msg.text());
    }
  });

  page.on("response", (response) => {
    if (response.status() === 404) {
      monitor.failedAssetResponses.push(`${response.status()} ${response.url()}`);
    }
  });

  return monitor;
}

export async function assertPageHealth(
  page: Page,
  monitor: PageHealthMonitor,
  options: HealthAssertionOptions = {}
): Promise<void> {
  const ignored = options.ignoreConsolePatterns ?? [];
  const filteredConsoleErrors = monitor.consoleErrors.filter(
    (entry) => !ignored.some((pattern) => pattern.test(entry))
  );

  expect(monitor.pageErrors, "Expected zero uncaught pageerror events").toEqual([]);
  expect(filteredConsoleErrors, "Expected zero console.error logs").toEqual([]);
  expect(monitor.failedAssetResponses, "Expected zero 404 asset responses").toEqual([]);

  const imageReport = await page.evaluate(() => {
    const broken: string[] = [];
    for (const img of Array.from(document.querySelectorAll("img"))) {
      // Skip CodeMirror 6 internal zero-size cursor/widget buffer images.
      if (img.classList.contains("cm-widgetBuffer")) continue;
      const style = window.getComputedStyle(img);
      if (style.display === "none" || style.visibility === "hidden") continue;
      if (!img.getAttribute("src") && img.getAttribute("aria-hidden") === "true") continue;
      if (!img.complete || img.naturalWidth <= 0) {
        broken.push(img.getAttribute("src") || "<empty-src>");
      }
    }
    return broken;
  });
  expect(imageReport, "Expected all visible <img> elements to load (naturalWidth > 0)").toEqual([]);

  const overflowReport = await page.evaluate((frameSelector) => {
    const issues: string[] = [];
    const docEl = document.documentElement;
    if (docEl.scrollWidth > docEl.clientWidth + 2) {
      issues.push(`document overflow: scrollWidth=${docEl.scrollWidth} > clientWidth=${docEl.clientWidth}`);
    }
    const frame = frameSelector
      ? document.querySelector<HTMLElement>(frameSelector)
      : document.querySelector<HTMLElement>(".rounded-xl.shadow-xl");
    if (frame) {
      const label = frameSelector || ".rounded-xl.shadow-xl";
      if (frame.scrollWidth > frame.clientWidth + 2) {
        issues.push(
          `frame horizontal overflow (${label}): scrollWidth=${frame.scrollWidth} > clientWidth=${frame.clientWidth}`
        );
      }
      if (frame.scrollLeft > 0) {
        issues.push(`frame horizontal scroll offset (${label}): scrollLeft=${frame.scrollLeft}`);
      }
      const child = frame.firstElementChild as HTMLElement | null;
      if (child) {
        if (child.scrollWidth > child.clientWidth + 2) {
          issues.push(
            `window overflow (${label} > :first-child): scrollWidth=${child.scrollWidth} > clientWidth=${child.clientWidth}`
          );
        }
        const frameRect = frame.getBoundingClientRect();
        const childRect = child.getBoundingClientRect();
        if (
          childRect.width > frameRect.width + 2 ||
          childRect.right > frameRect.right + 2 ||
          childRect.left < frameRect.left - 2
        ) {
          issues.push(
            `child clipped by frame (${label}): child=[${Math.round(childRect.left)},${Math.round(childRect.right)}] (${Math.round(childRect.width)}px) vs frame=[${Math.round(frameRect.left)},${Math.round(frameRect.right)}] (${Math.round(frameRect.width)}px)`
          );
        }
      }
    }
    return issues;
  }, options.frameSelector ?? null);
  expect(overflowReport, "Expected zero horizontal overflow inside window frame").toEqual([]);

  const rawI18nMatches = await page.evaluate((patternSource) => {
    const regex = new RegExp(patternSource, "g");
    const ignoredSuffix = /\.(?:cn|com|org|net|io|dev|app|ai|md|json|exe|msix|zip)$/i;
    const text = document.body?.innerText || "";
    const found = (text.match(regex) || []).filter((token) => !ignoredSuffix.test(token));
    return Array.from(new Set(found));
  }, RAW_I18N_KEY_PATTERN.source);
  expect(rawI18nMatches, "Expected zero raw untranslated i18n keys in visible UI").toEqual([]);
}

interface MissingBaselineEntry {
  snapshotName: string;
  expectedPath: string;
  testTitle: string;
  platform: string;
  recordedAt: string;
}

function recordMissingBaseline(entry: MissingBaselineEntry): void {
  const filePath = path.resolve(process.cwd(), "test-results", "missing-baselines.json");
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  let existing: MissingBaselineEntry[] = [];
  if (fs.existsSync(filePath)) {
    try {
      const parsed = JSON.parse(fs.readFileSync(filePath, "utf8"));
      if (Array.isArray(parsed)) existing = parsed;
    } catch {
      existing = [];
    }
  }
  const deduped = existing.filter(
    (item) => !(item.snapshotName === entry.snapshotName && item.platform === entry.platform)
  );
  deduped.push(entry);
  fs.writeFileSync(filePath, `${JSON.stringify(deduped, null, 2)}\n`, "utf8");
}

/**
 * Layer 2 curated visual baseline assertion.
 * - When `UPDATE_BASELINES=1` or the platform-locked baseline file exists, runs `toHaveScreenshot()`.
 * - When the baseline has not been committed yet (before initial Linux `update_baselines=true` PR),
 *   records a notice into `test-results/missing-baselines.json` and attaches a fresh screenshot
 *   so `SUMMARY.md` surfaces the missing baseline cleanly without false failures.
 */
export async function assertVisualBaseline(
  page: Page,
  testInfo: TestInfo,
  snapshotName: string
): Promise<void> {
  const expectedPath = testInfo.snapshotPath(snapshotName);
  const updating =
    process.env.UPDATE_BASELINES === "1" || testInfo.config.updateSnapshots === "all";

  if (!updating && !fs.existsSync(expectedPath)) {
    recordMissingBaseline({
      snapshotName,
      expectedPath: path.relative(process.cwd(), expectedPath),
      testTitle: testInfo.title,
      platform: process.platform,
      recordedAt: new Date().toISOString(),
    });
    const previewPath = testInfo.outputPath(`baseline-preview-${snapshotName}`);
    await page.screenshot({ path: previewPath, animations: "disabled" });
    await testInfo.attach(`baseline-preview-${snapshotName}`, {
      path: previewPath,
      contentType: "image/png",
    });
    testInfo.annotations.push({
      type: "missing-baseline",
      description: `Baseline not yet committed: ${path.relative(process.cwd(), expectedPath)}`,
    });
    return;
  }

  await expect(page).toHaveScreenshot(snapshotName, {
    animations: "disabled",
    maxDiffPixelRatio: 0.01,
  });
}
