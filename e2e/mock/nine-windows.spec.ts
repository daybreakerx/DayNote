import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page, type TestInfo } from "@playwright/test";
import {
  assertPageHealth,
  assertVisualBaseline,
  attachHealthMonitor,
} from "../helpers/health-assertions";

async function maybeAssertVisualBaseline(
  page: Page,
  testInfo: TestInfo,
  snapshotName: string
): Promise<void> {
  if (process.env.E2E_SKIP_BASELINES === "1") {
    return;
  }
  await assertVisualBaseline(page, testInfo, snapshotName);
}

test.describe("L2 9-Window Desktop UI Mock E2E", () => {
  test.beforeAll(() => {
    fs.rmSync(path.resolve(process.cwd(), "test-results", "missing-baselines.json"), { force: true });
  });

  test("1. StickyNoteWindow (/): create/edit Markdown, live preview, color, pin & collapse @smoke @golden", async ({
    page,
  }, testInfo) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();

    // Type Markdown and verify CodeMirror live preview renders the text
    await editor.click();
    await page.keyboard.press("Control+A");
    await page.keyboard.type("# E2E Mock Note\n\n- **Bold item**\n- Second bullet");
    await expect(editor).toContainText("E2E Mock Note");
    await expect(editor).toContainText("Bold item");

    // Toggle pin state via accessible button
    const pinButton = page.locator('button[aria-label*="置顶"], button[aria-label*="Pin"]').first();
    await expect(pinButton).toBeVisible();
    await pinButton.click();

    // Open overflow/more menu and switch note color theme if palette is available
    const moreButton = page.locator('button[aria-label*="更多"], button[aria-label*="More"]').first();
    if (await moreButton.isVisible()) {
      await moreButton.click();
      const colorSwatches = page.locator('button[aria-label*="暖黄"], button[aria-label*="雾蓝"], button[aria-label*="Blue"], button[aria-label*="Yellow"]');
      if ((await colorSwatches.count()) > 0) {
        await colorSwatches.first().click();
      } else {
        await page.keyboard.press("Escape");
      }
    }

    // Toggle collapse and expand back so visual baseline captures the full note
    const collapseButton = page
      .locator('button[aria-label*="折叠"], button[aria-label*="收起"], button[aria-label*="Collapse"]')
      .first();
    if (await collapseButton.isVisible()) {
      await collapseButton.click();
      const expandButton = page
        .locator('button[aria-label*="展开"], button[aria-label*="Expand"]')
        .first();
      await expect(expandButton).toBeVisible();
      await expandButton.click();
    }

    // Verify editor body is visible with typed Markdown and non-zero bounds inside the frame before capture
    await expect(editor).toBeVisible();
    await expect(editor).toContainText("E2E Mock Note");
    await expect(editor).toContainText("Bold item");
    const frameBox = await page.locator(".rounded-xl.shadow-xl").first().boundingBox();
    const editorBox = await editor.boundingBox();
    expect(frameBox, "Expected preview frame bounding box").not.toBeNull();
    expect(editorBox, "Expected editor bounding box after expand").not.toBeNull();
    if (frameBox && editorBox) {
      expect(editorBox.width).toBeGreaterThan(0);
      expect(editorBox.height).toBeGreaterThan(0);
      expect(editorBox.x).toBeGreaterThanOrEqual(frameBox.x - 1);
      expect(editorBox.x + editorBox.width).toBeLessThanOrEqual(frameBox.x + frameBox.width + 2);
    }

    await assertPageHealth(page, monitor);
    await maybeAssertVisualBaseline(page, testInfo, "sticky-note.png");
  });

  test("2. SettingsWindow (/?view=settings): switch across all settings tabs @smoke @golden", async ({
    page,
  }, testInfo) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=settings");

    const nav = page.locator("nav").first();
    await expect(nav).toBeVisible();
    const navButtons = nav.locator("button");
    const count = await navButtons.count();
    expect(count).toBeGreaterThanOrEqual(6);

    // Cycle through every tab: account, mcp, general, note/appearance, dock, shortcuts, about
    for (let i = 0; i < count; i += 1) {
      await navButtons.nth(i).click();
      await page.waitForTimeout(80);
      await assertPageHealth(page, monitor);
    }

    // Return to general tab for deterministic baseline
    await navButtons.nth(2).click();
    await page.waitForTimeout(100);
    await maybeAssertVisualBaseline(page, testInfo, "settings.png");
  });

  test("3. DocumentWindow (/?view=document): live preview & find bar @smoke @golden", async ({
    page,
  }, testInfo) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=document");

    const frame = page.locator(".rounded-xl.shadow-xl").first();
    await expect(frame).toBeVisible();
    await expect(page.locator(".cm-content").first()).toBeVisible();

    // Open find bar via Ctrl+F and enter a query
    await page.keyboard.press("Control+f");
    const findInput = page.locator('input[type="text"], input[type="search"]').first();
    if (await findInput.isVisible()) {
      await findInput.fill("DayNote");
      await page.waitForTimeout(100);
    }

    await assertPageHealth(page, monitor);
    await maybeAssertVisualBaseline(page, testInfo, "document.png");
  });

  test("4. TrayMenuWindow (/?view=tray): list notes, search & filter @smoke @golden", async ({
    page,
  }, testInfo) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=tray");

    const searchInput = page.locator("input").first();
    await expect(searchInput).toBeVisible();

    // Filter via search input then clear
    await searchInput.fill("DayNote");
    await page.waitForTimeout(100);
    await searchInput.fill("");
    await page.waitForTimeout(100);

    await assertPageHealth(page, monitor);
    await maybeAssertVisualBaseline(page, testInfo, "tray.png");
  });

  test("5. TrayPreviewWindow (/?view=tray-preview): renders cleanly @smoke", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=tray-preview");

    await expect(page.locator(".rounded-xl.shadow-xl").first()).toBeVisible();
    await assertPageHealth(page, monitor);
  });

  test("6. NotePopupWindow (/?view=note-popup): renders cleanly @smoke", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=note-popup");

    await expect(page.locator(".rounded-xl.shadow-xl").first()).toBeVisible();
    await assertPageHealth(page, monitor);
  });

  test("7. CheatSheetWindow (/?view=cheatsheet): renders cleanly with baseline @smoke @golden", async ({
    page,
  }, testInfo) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=cheatsheet");

    await expect(page.locator(".rounded-xl.shadow-xl").first()).toBeVisible();
    await assertPageHealth(page, monitor);
    await maybeAssertVisualBaseline(page, testInfo, "cheatsheet.png");
  });

  test("8. UpdaterWindow (/?view=updater): renders cleanly @smoke", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=updater");

    await expect(page.locator(".rounded-xl.shadow-xl").first()).toBeVisible();
    await assertPageHealth(page, monitor);
  });

  test("9. RecoveryWindow (/?view=recovery): renders cleanly @smoke", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=recovery");

    await expect(page.locator(".rounded-xl.shadow-xl").first()).toBeVisible();
    await assertPageHealth(page, monitor);
  });
});
