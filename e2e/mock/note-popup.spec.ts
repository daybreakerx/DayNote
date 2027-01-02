import { expect, test, type Page } from "@playwright/test";
import { assertPageHealth, attachHealthMonitor } from "../helpers/health-assertions";

const POPUP_KINDS = [
  "more-menu",
  "welcome-guide",
  "sync-alert",
  "overflow-tabs",
] as const;

const POPUP_THEMES = ["light", "dark"] as const;
const NARROW_WIDTHS = [200, 240] as const;

async function assertZeroControlClipping(page: Page, label: string): Promise<void> {
  const report = await page.evaluate(() => {
    const issues: string[] = [];
    const frame = document.querySelector<HTMLElement>(".rounded-xl.shadow-xl");
    if (!frame) {
      return ["missing .rounded-xl.shadow-xl frame"];
    }
    const frameRect = frame.getBoundingClientRect();
    if (frameRect.width <= 0 || frameRect.height <= 0) {
      issues.push(`empty frame rect: ${frameRect.width}x${frameRect.height}`);
    }
    if (frame.scrollWidth > frame.clientWidth + 2) {
      issues.push(`frame scrollWidth=${frame.scrollWidth} > clientWidth=${frame.clientWidth}`);
    }
    if (frame.scrollHeight > frame.clientHeight + 2) {
      issues.push(`frame scrollHeight=${frame.scrollHeight} > clientHeight=${frame.clientHeight}`);
    }

    const controls = Array.from(
      frame.querySelectorAll<HTMLElement>('button, [role="button"]')
    );
    if (controls.length === 0) {
      issues.push("no interactive controls rendered");
    }

    for (const el of controls) {
      const style = window.getComputedStyle(el);
      if (style.display === "none" || style.visibility === "hidden") continue;
      if (el.hasAttribute("title")) {
        issues.push(`forbidden native title= on control: "${el.innerText || el.getAttribute("aria-label")}"`);
      }
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) {
        issues.push(`zero-size control: "${el.innerText || el.getAttribute("aria-label")}"`);
        continue;
      }
      if (
        rect.left < frameRect.left - 1.5 ||
        rect.right > frameRect.right + 1.5 ||
        rect.top < frameRect.top - 1.5 ||
        rect.bottom > frameRect.bottom + 1.5
      ) {
        issues.push(
          `control clipped "${(el.innerText || el.getAttribute("aria-label") || "").trim()}": ` +
            `el=[${Math.round(rect.left)},${Math.round(rect.top)},${Math.round(rect.right)},${Math.round(rect.bottom)}] vs ` +
            `frame=[${Math.round(frameRect.left)},${Math.round(frameRect.top)},${Math.round(frameRect.right)},${Math.round(frameRect.bottom)}]`
        );
      }
    }
    return issues;
  });

  expect(report, `Expected zero control clipping or native title= in ${label}`).toEqual([]);
}

test.describe("L2 NotePopup narrow-window & custom Tooltip assertions (@full)", () => {
  test("1. All 4 mock kinds render without clipping at 200px & 240px in light & dark themes @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);

    for (const width of NARROW_WIDTHS) {
      await page.setViewportSize({ width, height: 420 });
      for (const theme of POPUP_THEMES) {
        for (const kind of POPUP_KINDS) {
          const url = `/?view=note-popup&mockKind=${kind}&theme=${theme}&width=${width}`;
          await page.goto(url);
          const frame = page.locator(".rounded-xl.shadow-xl").first();
          await expect(frame).toBeVisible();
          await expect(frame.locator("button").first()).toBeVisible();

          // Wait a tick for ResizeObserver height sync to settle
          await page.waitForTimeout(50);

          await assertZeroControlClipping(page, `${kind}/${theme}/${width}px`);
          await assertPageHealth(page, monitor);
        }
      }
    }
  });

  test("2. more-menu at 200px: swatch hover label updates cleanly without occluding menu below @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    const nativeDialogs: string[] = [];
    page.on("dialog", async (dialog) => {
      nativeDialogs.push(dialog.message());
      await dialog.dismiss();
    });

    await page.setViewportSize({ width: 200, height: 420 });
    await page.goto("/?view=note-popup&mockKind=more-menu&theme=light&width=200");

    const colorLabel = page.getByTestId("note-popup-color-label");
    await expect(colorLabel).toBeVisible();
    const initialLabel = (await colorLabel.innerText()).trim();
    expect(initialLabel.length).toBeGreaterThan(0);

    // Hover the dark Graphite swatch and verify header label updates without floating tooltip occlusion
    const graphiteSwatch = page
      .locator('button[aria-label="深灰"], button[aria-label="Graphite"]')
      .first();
    await expect(graphiteSwatch).toBeVisible();
    await graphiteSwatch.hover();
    await expect(colorLabel).toHaveText(/深灰|Graphite/);

    // Verify no floating tooltip occludes the Rename menu button right below the swatches
    await page.waitForTimeout(320);
    await expect(page.locator('[role="tooltip"]')).toHaveCount(0);
    const renameBtn = page
      .locator('button:has-text("重命名"), button:has-text("Rename")')
      .first();
    await expect(renameBtn).toBeVisible();

    // Clicking the Graphite swatch updates popup background live to dark theme
    const card = page.locator(".rounded-xl.shadow-xl > div > div").first();
    const lightBg = await card.evaluate((el) => getComputedStyle(el).backgroundColor);
    expect(lightBg).not.toBe("rgba(0, 0, 0, 0)");
    await graphiteSwatch.click();
    await expect
      .poll(() => card.evaluate((el) => getComputedStyle(el).backgroundColor))
      .not.toBe(lightBg);

    // Custom two-step delete confirmation triggers zero native dialogs
    const deleteBtn = page
      .locator('button:has-text("删除便签"), button:has-text("Delete note")')
      .first();
    await deleteBtn.click();
    const confirmDeleteBtn = page
      .locator(
        'button:has-text("再次点击确认删除"), button:has-text("Click again to confirm delete")'
      )
      .first();
    await expect(confirmDeleteBtn).toBeVisible();
    await confirmDeleteBtn.click();
    expect(nativeDialogs).toEqual([]);

    await assertZeroControlClipping(page, "more-menu/200px/after-interactions");
    await assertPageHealth(page, monitor);
  });

  test("3. welcome-guide & sync-alert at 200px: dismiss Tooltip stays inside viewport bounds @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.setViewportSize({ width: 200, height: 260 });

    for (const kind of ["welcome-guide", "sync-alert"] as const) {
      await page.goto(`/?view=note-popup&mockKind=${kind}&theme=dark&width=200`);
      const dismissIconBtn = page
        .locator('button[aria-label="不再提示"], button[aria-label="Don\'t remind"]')
        .first();
      await expect(dismissIconBtn).toBeVisible();
      await expect(dismissIconBtn).not.toHaveAttribute("title", /.+/);

      await dismissIconBtn.hover();
      const tooltip = page.locator('[role="tooltip"]').first();
      await expect(tooltip).toBeVisible({ timeout: 2_000 });

      const tipBox = await tooltip.boundingBox();
      expect(tipBox, `Expected visible tooltip box for ${kind}`).not.toBeNull();
      if (tipBox) {
        expect(tipBox.x).toBeGreaterThanOrEqual(0);
        expect(tipBox.y).toBeGreaterThanOrEqual(0);
        expect(tipBox.x + tipBox.width).toBeLessThanOrEqual(200);
        expect(tipBox.y + tipBox.height).toBeLessThanOrEqual(260);
      }

      // Click dismiss button cleanly without throwing
      await dismissIconBtn.click();
      await assertPageHealth(page, monitor);
    }
  });

  test("4. overflow-tabs at 200px: long tab titles truncate cleanly and close-tab updates list @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.setViewportSize({ width: 200, height: 320 });
    await page.goto("/?view=note-popup&mockKind=overflow-tabs&theme=light&width=200");

    const rows = page.locator('[role="button"]');
    await expect(rows).toHaveCount(3);
    await assertZeroControlClipping(page, "overflow-tabs/200px");

    // Hover first tab row and click its hide/close button -> list shrinks from 3 to 2
    const firstRow = rows.first();
    await firstRow.hover();
    const closeBtn = firstRow.locator("button").first();
    await expect(closeBtn).toBeVisible();
    await closeBtn.click();
    await expect(rows).toHaveCount(2);

    // Click remaining tab row cleanly without error
    await rows.first().click();
    await assertPageHealth(page, monitor);
  });

  test("5. DocumentWindow: outline items & resize handles use custom Tooltip with zero native title= @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=document");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();
    await editor.click();
    await page.keyboard.press("Control+A");
    await page.keyboard.type(
      "# Outline Heading For Tooltip Check\n\nBody content for width resize handle verification."
    );

    // Open outline sidebar and verify outline item has no title= and shows custom Tooltip on hover
    const outlineToggle = page
      .locator('button[aria-label*="大纲"], button[aria-label*="outline" i]')
      .first();
    await outlineToggle.click();

    const outlineBtn = page
      .locator('aside button:has-text("Outline Heading For Tooltip Check")')
      .first();
    await expect(outlineBtn).toBeVisible();
    await expect(outlineBtn).not.toHaveAttribute("title", /.+/);
    await outlineBtn.hover();
    await expect(page.locator('[role="tooltip"]').first()).toContainText(
      "Outline Heading For Tooltip Check"
    );

    // Close outline so symmetric resize handles are visible on wide document canvas
    await outlineToggle.click();

    const separators = page.locator('[role="separator"][aria-orientation="vertical"]');
    await expect(separators).toHaveCount(2);

    const leftHandle = separators.first();
    const rightHandle = separators.nth(1);
    await expect(leftHandle).not.toHaveAttribute("title", /.+/);
    await expect(rightHandle).not.toHaveAttribute("title", /.+/);

    // Verify full vertical hit area is preserved (not collapsed by Tooltip wrapper)
    const leftBox = await leftHandle.boundingBox();
    const rightBox = await rightHandle.boundingBox();
    expect(leftBox && leftBox.height).toBeGreaterThan(200);
    expect(rightBox && rightBox.height).toBeGreaterThan(200);

    // Hover left handle -> custom Tooltip appears inside viewport
    await leftHandle.hover();
    const handleTip = page.locator('[role="tooltip"]').first();
    await expect(handleTip).toBeVisible({ timeout: 2_000 });
    const tipBox = await handleTip.boundingBox();
    expect(tipBox).not.toBeNull();
    if (tipBox && leftBox) {
      expect(tipBox.x).toBeGreaterThanOrEqual(leftBox.x);
      expect(tipBox.x + tipBox.width).toBeLessThanOrEqual(1280);
    }

    // Verify pointer drag still works on resize handle
    if (rightBox) {
      const startX = rightBox.x + rightBox.width / 2;
      const startY = rightBox.y + rightBox.height / 2;
      await page.mouse.move(startX, startY);
      await page.mouse.down();
      await page.mouse.move(startX + 40, startY, { steps: 4 });
      await page.mouse.up();
    }

    // Global zero native title= check across DocumentWindow
    const titledCount = await page.locator("[title]").count();
    expect(titledCount).toBe(0);

    await assertPageHealth(page, monitor);
  });
});
