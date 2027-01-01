import { expect, test, type Page } from "@playwright/test";
import { assertPageHealth, attachHealthMonitor } from "../helpers/health-assertions";

const MOCK_NOTES_KEY = "daynote.mock.notes";

function buildSeedNotes() {
  const now = new Date().toISOString();
  return [
    {
      meta: {
        id: "seed-desktop-1",
        title: "Alpha Desktop Task",
        x: 100,
        y: 100,
        width: 340,
        height: 400,
        color: "yellow",
        pinned: false,
        collapsed: false,
        visible: true,
        dockEdge: null,
        createdAt: now,
        updatedAt: now,
      },
      content:
        "# Alpha Heading\n\n## Alpha Subheading\n\nDesktop alpha body text with DayNote keyword.\n\n- [ ] Unchecked item\n- [x] Checked item\n\n```ts\nconst greeting = 'hello DayNote';\n```\n",
    },
    {
      meta: {
        id: "seed-docked-2",
        title: "Beta Docked Note",
        x: 160,
        y: 140,
        width: 340,
        height: 400,
        color: "blue",
        pinned: true,
        collapsed: false,
        visible: true,
        dockEdge: "right",
        createdAt: now,
        updatedAt: now,
      },
      content: "# Beta Heading\n\nDocked beta reminder content.\n",
    },
    {
      meta: {
        id: "seed-hidden-3",
        title: "Gamma Hidden Archive",
        x: 200,
        y: 180,
        width: 340,
        height: 400,
        color: "green",
        pinned: false,
        collapsed: false,
        visible: false,
        dockEdge: null,
        createdAt: now,
        updatedAt: now,
      },
      content: "# Gamma Heading\n\nHidden gamma archive entry.\n",
    },
  ];
}

async function seedMockNotes(page: Page, notes = buildSeedNotes()): Promise<void> {
  await page.addInitScript(
    ({ key, payload }) => {
      window.localStorage.setItem(key, JSON.stringify(payload));
    },
    { key: MOCK_NOTES_KEY, payload: notes }
  );
}

test.describe("L2 Deep Interactions (@full)", () => {
  test("1. StickyNoteWindow: multi-tab create, switch & close @full", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();

    // Open more menu and create a new tab so a cold window enters multi-tab mode on the first click.
    const moreBtn = page.locator('button[aria-label="更多选项"], button[aria-label="More options"]').first();
    await expect(moreBtn).toBeVisible();
    await moreBtn.click();

    const newTabItem = page.locator('button:has-text("新建标签页"), button:has-text("New tab")').first();
    await expect(newTabItem).toBeVisible();
    await newTabItem.click();

    const tablist = page.locator('[aria-label="便签标签页"], [aria-label="Note tabs"]').first();
    await expect(tablist).toBeVisible();

    // Verify 2 tabs exist immediately on first create (either both visible or 1 visible + "+1" overflow
    // when the default welcome title exceeds the 360px preview header's two-tab expansion threshold).
    const tabItems = tablist.locator('[role="tab"]');
    const overflowBtn = tablist
      .locator('button[aria-label*="更多标签页"], button[aria-label*="More tabs"]')
      .first();

    // Wait for tab strip layout to settle into either 2 visible tabs or 1 visible tab + overflow button.
    await expect
      .poll(async () => (await tabItems.count()) === 2 || (await overflowBtn.isVisible()))
      .toBe(true);

    if ((await tabItems.count()) === 2) {
      await tabItems.first().click();
      await expect(tabItems.first()).toHaveAttribute("aria-selected", "true");
      await tabItems.nth(1).click();
      await expect(tabItems.nth(1)).toHaveAttribute("aria-selected", "true");
    } else {
      await expect(tabItems).toHaveCount(1);
      await expect(overflowBtn).toBeVisible();
      await expect(overflowBtn).toContainText("+1");

      const firstActiveTitle = (await tabItems.first().innerText()).trim();
      const overflowPopover = page
        .locator("div")
        .filter({ hasText: /其余标签页\s*\(\d+\)|Other tabs\s*\(\d+\)/ })
        .filter({ has: page.locator('[role="button"]') })
        .last();

      // Switch to the overflowed tab and verify active tab updates dynamically (locale-agnostic)
      await overflowBtn.click();
      const overflowItem = overflowPopover.locator('[role="button"]').first();
      await expect(overflowItem).toBeVisible();
      await overflowItem.click();
      await expect
        .poll(async () => (await tabItems.first().innerText()).trim())
        .not.toBe(firstActiveTitle);
      await expect(tabItems.first()).toHaveAttribute("aria-selected", "true");

      // Switch back to the newly created tab via overflow menu
      await overflowBtn.click();
      await expect(overflowItem).toBeVisible();
      await overflowItem.click();
      await expect
        .poll(async () => (await tabItems.first().innerText()).trim())
        .toBe(firstActiveTitle);
      await expect(tabItems.first()).toHaveAttribute("aria-selected", "true");
    }

    // Close the active tab via accessible hide-tab button -> returns to single-tab mode
    const activeTab = tablist.locator('[role="tab"][aria-selected="true"]').first();
    await activeTab.hover();
    const closeTabBtn = activeTab
      .locator('button[aria-label*="隐藏"], button[aria-label*="Hide"], button[aria-label*="关闭"]')
      .first();
    await expect(closeTabBtn).toBeVisible();
    await closeTabBtn.click();
    await expect(tablist).toHaveCount(0);

    await assertPageHealth(page, monitor);
  });

  test("2. StickyNoteWindow: todo checkbox toggle & fenced code block rendering @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await seedMockNotes(page);
    await page.goto("/?noteId=seed-desktop-1");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();
    await expect(editor).toContainText("Unchecked item");

    // Verify fenced code block renders inside CodeMirror
    await expect(editor).toContainText("greeting");

    // Locate task list checkboxes rendered by @daybreakerx/markdown-editor
    const checkboxes = page.locator('.cm-content input[type="checkbox"]');
    const checkboxCount = await checkboxes.count();
    expect(checkboxCount).toBeGreaterThanOrEqual(2);

    const firstBox = checkboxes.first();
    const initialChecked = await firstBox.isChecked();
    await firstBox.click();
    await expect(firstBox).toBeChecked({ checked: !initialChecked });

    // Toggle back to confirm reversible state update
    await firstBox.click();
    await expect(firstBox).toBeChecked({ checked: initialChecked });

    await assertPageHealth(page, monitor);
  });

  test("3. StickyNoteWindow: font zoom increase, decrease & reset @full", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();
    await editor.click();

    const readBadgeSize = async (): Promise<number> => {
      const badge = page.locator("div, span").filter({ hasText: /^\d+px$/ }).first();
      await expect(badge).toBeVisible();
      const raw = (await badge.textContent())?.trim() ?? "";
      return Number.parseInt(raw.replace("px", ""), 10);
    };

    // Reset first to establish deterministic baseline size
    await page.keyboard.press("Control+0");
    const defaultSize = await readBadgeSize();
    expect(defaultSize).toBeGreaterThan(0);

    // Increase font size via Ctrl+=
    await page.keyboard.press("Control+=");
    const increasedSize = await readBadgeSize();
    expect(increasedSize).toBeGreaterThan(defaultSize);

    // Decrease font size via Ctrl+-
    await page.keyboard.press("Control+-");
    const decreasedSize = await readBadgeSize();
    expect(decreasedSize).toBeLessThan(increasedSize);

    // Reset back to default via Ctrl+0
    await page.keyboard.press("Control+0");
    const resetSize = await readBadgeSize();
    expect(resetSize).toBe(defaultSize);

    await assertPageHealth(page, monitor);
  });

  test("4. StickyNoteWindow: dark/light theme color switch & custom delete confirm (zero window.confirm) @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    const nativeDialogs: string[] = [];
    page.on("dialog", async (dialog) => {
      nativeDialogs.push(`${dialog.type()}: ${dialog.message()}`);
      await dialog.dismiss();
    });

    await page.goto("/");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();

    const noteCard = page.locator(".rounded-xl.shadow-xl > div").first();
    const lightBg = await noteCard.evaluate((el) => getComputedStyle(el).backgroundColor);

    const moreBtn = page.locator('button[aria-label="更多选项"], button[aria-label="More options"]').first();
    await moreBtn.click();

    // Switch to dark Graphite theme swatch and verify background changes
    const darkSwatch = page
      .locator('button[aria-label="深灰"], button[aria-label="Graphite"]')
      .first();
    await expect(darkSwatch).toBeVisible();
    await darkSwatch.click();

    await expect
      .poll(() => noteCard.evaluate((el) => getComputedStyle(el).backgroundColor))
      .not.toBe(lightBg);
    await assertPageHealth(page, monitor);

    // Switch back to warm paper yellow
    await moreBtn.click();
    const yellowSwatch = page
      .locator('button[aria-label="米黄"], button[aria-label="Cream"], button[aria-label="Yellow"]')
      .first();
    await expect(yellowSwatch).toBeVisible();
    await yellowSwatch.click();

    // Verify custom two-step inline delete confirmation triggers zero native window.confirm dialogs
    await moreBtn.click();
    const deleteBtn = page.locator('button:has-text("删除便签"), button:has-text("Delete note")').first();
    await expect(deleteBtn).toBeVisible();
    await deleteBtn.click();

    const confirmBtn = page
      .locator('button:has-text("再次点击确认删除"), button:has-text("Click again to confirm delete")')
      .first();
    await expect(confirmBtn).toBeVisible();
    expect(nativeDialogs, "Expected zero native window.confirm/alert/prompt dialogs").toEqual([]);

    // Dismiss menu without deleting so state stays clean
    await page.keyboard.press("Escape");
    await assertPageHealth(page, monitor);
  });

  test("5. SettingsWindow: panel interactions, live language switch & zero native <select> @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=settings");

    const nav = page.locator("nav").first();
    await expect(nav).toBeVisible();
    const navButtons = nav.locator("button");
    const count = await navButtons.count();
    expect(count).toBeGreaterThanOrEqual(7);

    // Hard UI rule (docs/dev/ui-and-reuse-guidelines.md): zero native <select> across every settings panel
    for (let i = 0; i < count; i += 1) {
      await navButtons.nth(i).click();
      await page.waitForTimeout(60);
      await expect(
        page.locator("select"),
        `Expected zero native <select> elements on settings panel index ${i}`
      ).toHaveCount(0);
      await assertPageHealth(page, monitor);
    }

    // Switch to General tab (index 2) and test live language toggle: zh-CN -> English -> zh-CN
    await navButtons.nth(2).click();
    const enBtn = page.locator('button:has-text("English")').first();
    await expect(enBtn).toBeVisible();
    await enBtn.click();
    await expect(nav).toContainText("General");
    await expect(nav).toContainText("Shortcuts");

    const zhBtn = page.locator('button:has-text("简体中文")').first();
    await expect(zhBtn).toBeVisible();
    await zhBtn.click();
    await expect(nav).toContainText("常规");
    await expect(nav).toContainText("快捷键");

    await expect(page.locator("select")).toHaveCount(0);
    await assertPageHealth(page, monitor);
  });

  test("6. DocumentWindow: find bar highlight/jump & outline expand/click @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=document");

    const editor = page.locator(".cm-content").first();
    await expect(editor).toBeVisible();
    await editor.click();
    await page.keyboard.press("Control+A");
    await page.keyboard.type(
      "# Alpha Heading\n\n## Alpha Subheading\n\nBody text mentioning Alpha twice: Alpha."
    );
    await expect(editor).toContainText("Alpha Subheading");

    // Open Find bar via Ctrl+F and search for a term that appears multiple times
    await page.keyboard.press("Control+f");
    const findInput = page
      .locator('input[aria-label="查找"], input[aria-label="Find"], input[type="text"]')
      .first();
    await expect(findInput).toBeVisible();
    await findInput.fill("Alpha");

    const nextBtn = page
      .locator('button[aria-label*="下一个"], button[aria-label*="Next"]')
      .first();
    const prevBtn = page
      .locator('button[aria-label*="上一个"], button[aria-label*="Previous"], button[aria-label*="Prev"]')
      .first();
    await expect(nextBtn).toBeVisible();
    await expect(prevBtn).toBeVisible();

    // Verify match counter appears and updates when navigating
    const findBarContainer = findInput.locator("..").locator("..");
    await expect(findBarContainer).toContainText(/\d+\s*\/\s*\d+/);
    const beforeCounter = await findBarContainer.innerText();
    await nextBtn.click();
    const afterNextCounter = await findBarContainer.innerText();
    expect(afterNextCounter).not.toBe(beforeCounter);
    await prevBtn.click();

    // Close find bar
    await page.keyboard.press("Escape");

    // Expand Outline (TOC) sidebar and click heading entry
    const outlineToggle = page
      .locator('button[aria-label*="大纲"], button[aria-label*="outline" i]')
      .first();
    await expect(outlineToggle).toBeVisible();
    await outlineToggle.click();

    const outlinePanel = page.locator('aside[aria-label="大纲"], aside[aria-label="Outline"], nav[aria-label="大纲"], nav[aria-label="Outline"]').first();
    await expect(outlinePanel).toBeVisible();
    const subheadingBtn = outlinePanel.locator('button:has-text("Alpha Subheading")').first();
    await expect(subheadingBtn).toBeVisible();
    await subheadingBtn.click();

    await assertPageHealth(page, monitor);
  });

  test("7. TrayMenuWindow: search filter & status chips (avoiding 4 mock no-op actions) @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await seedMockNotes(page);
    await page.goto("/?view=tray");

    // Note: TrayMenuWindow supports search + status chips (all/desktop/docked/hidden).
    // Deliberately avoids clicking the 4 Mock no-op buttons:
    // openSettings / openCheatSheet / quitApp / hideTrayMenu.
    await expect(page.getByText("Alpha Desktop Task")).toBeVisible();
    await expect(page.getByText("Beta Docked Note")).toBeVisible();
    await expect(page.getByText("Gamma Hidden Archive")).toBeVisible();

    // Status chip filtering
    await page.locator('button:has-text("贴边"), button:has-text("Docked")').first().click();
    await expect(page.getByText("Beta Docked Note")).toBeVisible();
    await expect(page.getByText("Alpha Desktop Task")).toHaveCount(0);
    await expect(page.getByText("Gamma Hidden Archive")).toHaveCount(0);

    await page.locator('button:has-text("已隐藏"), button:has-text("Hidden")').first().click();
    await expect(page.getByText("Gamma Hidden Archive")).toBeVisible();
    await expect(page.getByText("Beta Docked Note")).toHaveCount(0);

    await page.locator('button:has-text("桌面"), button:has-text("Desktop")').first().click();
    await expect(page.getByText("Alpha Desktop Task")).toBeVisible();
    await expect(page.getByText("Gamma Hidden Archive")).toHaveCount(0);

    // Return to All before search assertions (use regex anchor to avoid matching "全部显示"/"全部隐藏" footer buttons)
    await page.getByRole("button", { name: /^(?:全部|All)\s*\d*$/ }).first().click();
    await expect(page.getByText("Alpha Desktop Task")).toBeVisible();
    await expect(page.getByText("Beta Docked Note")).toBeVisible();

    // Search filter assertions (matching + empty state + clear)
    const searchInput = page.locator("input").first();
    await searchInput.fill("Beta");
    await expect(page.getByText("Beta Docked Note")).toBeVisible();
    await expect(page.getByText("Alpha Desktop Task")).toHaveCount(0);

    await searchInput.fill("non-existent-query-xyz");
    await expect(page.getByText("Beta Docked Note")).toHaveCount(0);
    await expect(page.getByText("Alpha Desktop Task")).toHaveCount(0);

    await searchInput.fill("");
    await expect(page.getByText("Alpha Desktop Task")).toBeVisible();
    await expect(page.getByText("Beta Docked Note")).toBeVisible();
    await expect(page.getByText("Gamma Hidden Archive")).toBeVisible();

    await assertPageHealth(page, monitor);
  });

  test("8. TrayPreviewWindow: preview rendering & hide/restore toggle @full", async ({ page }) => {
    const monitor = attachHealthMonitor(page);
    await seedMockNotes(page);
    await page.goto("/?view=tray-preview");

    await expect(page.getByText("Alpha Desktop Task")).toBeVisible();
    await expect(page.getByText("Alpha Heading")).toBeVisible();

    // Click Hide button -> transitions to hidden state showing Restore button
    const hideBtn = page.locator('button:has-text("隐藏"), button:has-text("Hide")').first();
    await expect(hideBtn).toBeVisible();
    await hideBtn.click();

    const restoreBtn = page
      .locator('button:has-text("恢复"), button:has-text("Restore")')
      .first();
    await expect(restoreBtn).toBeVisible();

    // Click Restore -> transitions back to desktop state showing Hide button
    await restoreBtn.click();
    await expect(hideBtn).toBeVisible();

    await assertPageHealth(page, monitor);
  });

  test("9. NotePopupWindow: browser mock null-state guard renders cleanly @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    const nativeDialogs: string[] = [];
    page.on("dialog", async (dialog) => {
      nativeDialogs.push(dialog.message());
      await dialog.dismiss();
    });

    await page.goto("/?view=note-popup");

    const frame = page.locator(".rounded-xl.shadow-xl").first();
    await expect(frame).toBeVisible();
    const box = await frame.boundingBox();
    expect(box, "Expected note-popup mock frame dimensions").not.toBeNull();
    if (box) {
      expect(box.width).toBeGreaterThan(0);
      expect(box.height).toBeGreaterThan(0);
    }

    // In browser mock mode, notePopupBridge.getState() returns null cleanly without throwing.
    await page.keyboard.press("Escape");
    expect(nativeDialogs).toEqual([]);
    await assertPageHealth(page, monitor);
  });

  test("10. CheatSheetWindow: tab switch, category filter, search & pin toggle @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    await page.goto("/?view=cheatsheet");

    const syntaxTab = page.locator('button[role="tab"]:has-text("语法"), button[role="tab"]:has-text("Syntax")').first();
    const keysTab = page.locator('button[role="tab"]:has-text("快捷键"), button[role="tab"]:has-text("Shortcuts")').first();
    await expect(syntaxTab).toHaveAttribute("aria-selected", "true");

    // Switch to Shortcuts tab and back
    await keysTab.click();
    await expect(keysTab).toHaveAttribute("aria-selected", "true");
    await syntaxTab.click();
    await expect(syntaxTab).toHaveAttribute("aria-selected", "true");

    // Filter with search query and verify empty state + clear button
    const searchInput = page.locator("input[type='text']").first();
    await searchInput.fill("no-such-syntax-xyz");
    await expect(page.getByText(/没有匹配项|未找到匹配|No matching|No matches/i)).toBeVisible();

    const clearBtn = page
      .locator('button[aria-label*="清空"], button[aria-label*="清除"], button[aria-label*="Clear"]')
      .first();
    await expect(clearBtn).toBeVisible();
    await clearBtn.click();
    await expect(searchInput).toHaveValue("");

    // Toggle pin state button
    const unpinBtn = page.locator('button[aria-label*="取消置顶"], button[aria-label*="Unpin"]').first();
    await expect(unpinBtn).toBeVisible();
    await unpinBtn.click();
    const pinBtn = page.locator('button[aria-label*="置顶"], button[aria-label*="Pin"]').first();
    await expect(pinBtn).toBeVisible();
    await pinBtn.click();

    await assertPageHealth(page, monitor);
  });

  test("11. UpdaterWindow: mock available, up_to_date & error_retry states @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);

    // Default available update state
    await page.goto("/?view=updater");
    await expect(page.getByText("0.2.5")).toBeVisible({ timeout: 5_000 });
    await assertPageHealth(page, monitor);

    // Up-to-date mock state
    await page.goto("/?view=updater&mockUpdater=up_to_date");
    await expect(page.getByText(/已是最新|up to date/i).first()).toBeVisible({ timeout: 5_000 });
    await assertPageHealth(page, monitor);

    // Retryable error mock state
    await page.goto("/?view=updater&mockUpdater=error_retry");
    await expect(page.getByText(/无法连接|network|proxy/i).first()).toBeVisible({ timeout: 5_000 });
    await expect(page.locator('button:has-text("重试"), button:has-text("Retry")').first()).toBeVisible();
    await assertPageHealth(page, monitor);
  });

  test("12. RecoveryWindow: expand log summary & custom two-step reset confirm @full", async ({
    page,
  }) => {
    const monitor = attachHealthMonitor(page);
    const nativeDialogs: string[] = [];
    page.on("dialog", async (dialog) => {
      nativeDialogs.push(dialog.message());
      await dialog.dismiss();
    });

    await page.goto("/?view=recovery");

    // Toggle crash log summary expansion
    const logToggle = page
      .locator('button:has-text("查看最近崩溃日志摘要"), button:has-text("View recent crash log")')
      .first();
    await expect(logToggle).toBeVisible({ timeout: 5_000 });
    await logToggle.click();

    const logHide = page
      .locator('button:has-text("收起崩溃日志摘要"), button:has-text("Hide crash log")')
      .first();
    await expect(logHide).toBeVisible();
    await logHide.click();

    // Verify reset layout uses custom inline confirmation (zero window.confirm)
    const resetLayoutBtn = page
      .locator('button:has-text("重置窗口布局"), button:has-text("Reset window layout")')
      .first();
    await expect(resetLayoutBtn).toBeVisible();
    await resetLayoutBtn.click();

    await expect(
      page.locator('button:has-text("确认重置"), button:has-text("Confirm reset")').first()
    ).toBeVisible();
    expect(nativeDialogs, "Expected zero native dialogs in RecoveryWindow").toEqual([]);

    // Cancel confirmation cleanly
    const cancelBtn = page.locator('button:has-text("取消"), button:has-text("Cancel")').first();
    if (await cancelBtn.isVisible()) {
      await cancelBtn.click();
    }

    await assertPageHealth(page, monitor);
  });
});
