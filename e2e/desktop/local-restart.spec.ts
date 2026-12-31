import fs from "node:fs";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { startCdpScreencastRecorder } from "./cdp-recorder";
import {
  ensureDesktopBinaryOrSkip,
  launchIsolatedDayNote,
  type DayNoteSession,
} from "./tauri-harness";

interface DesktopNoteRecord {
  content?: string;
  meta?: {
    id?: string;
    title?: string;
    color?: string;
    pinned?: boolean;
    collapsed?: boolean;
  };
}

test.describe("L3 Desktop Restart Persistence", () => {
  test("restores Markdown, color, pinned, and collapsed state across full process restart @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);

    let session1: DayNoteSession | null = null;
    let session2: DayNoteSession | null = null;
    let preservedRoot = "";
    const videoPath = testInfo.outputPath("desktop-local-restart.mp4");
    let recorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;

    try {
      // Phase 1: Launch first process and preserve profileDir & notesDir on exit
      session1 = await launchIsolatedDayNote({
        skipLogoutOnTeardown: true,
        preserveDirsOnTeardown: true,
      });
      preservedRoot = session1.tempRoot;

      const notePage1 = await session1.findWindow(null, 25_000);
      const editor1 = notePage1.locator(".cm-content").first();
      await expect(editor1).toBeVisible({ timeout: 15_000 });

      const marker = `RestartPersist-${Date.now()}`;
      const expectedBody = `# ${marker}\n\n- [ ] Restart checklist item\n- **Preserved across reboot**`;

      await editor1.click();
      await notePage1.keyboard.press("Control+A");
      await notePage1.keyboard.type(expectedBody);

      // Change theme color to mint via More Options menu while expanded
      const moreBtn1 = notePage1
        .locator('button[aria-label="更多选项"], button[aria-label="More options"]')
        .first();
      await expect(moreBtn1).toBeVisible({ timeout: 10_000 });
      await moreBtn1.click();

      const mintSwatch = notePage1
        .locator('button[aria-label="薄荷"], button[aria-label="Mint"]')
        .first();
      await expect(mintSwatch).toBeVisible({ timeout: 10_000 });
      await mintSwatch.click();
      // Close menu if still open
      await notePage1.keyboard.press("Escape").catch(() => {});

      // Hover header inside .group/win so hover-revealed pin/collapse buttons expand from w-0
      await moreBtn1.hover();

      // Toggle pinned (always on top)
      const pinBtn1 = notePage1
        .locator(
          'button[aria-label*="置顶"], button[aria-label*="Always on top"], button[aria-label*="Pin"], button[aria-label*="Unpin"]'
        )
        .first();
      await expect(pinBtn1).toBeVisible({ timeout: 10_000 });
      await pinBtn1.click();

      // Keep window header hovered before clicking hover-revealed collapse button
      await moreBtn1.hover();

      // Toggle collapsed state
      const collapseBtn1 = notePage1
        .locator('button[aria-label="折叠便签"], button[aria-label="Collapse note"]')
        .first();
      await expect(collapseBtn1).toBeVisible({ timeout: 10_000 });
      await collapseBtn1.click();

      // Wait until .md and .daynote/meta.json both reflect all mutations on disk
      const metaPath = path.join(session1.notesDir, ".daynote", "meta.json");
      await expect
        .poll(
          () => {
            const mdFiles = fs
              .readdirSync(session1!.notesDir)
              .filter((name) => name.toLowerCase().endsWith(".md"));
            const hasMd = mdFiles.some((file) =>
              fs.readFileSync(path.join(session1!.notesDir, file), "utf8").includes(marker)
            );
            if (!hasMd || !fs.existsSync(metaPath)) return null;
            const metaText = fs.readFileSync(metaPath, "utf8");
            return {
              hasMd,
              hasMint: metaText.includes('"mint"'),
              hasPinned: metaText.includes('"pinned":true') || metaText.includes('"pinned": true'),
              hasCollapsed:
                metaText.includes('"collapsed":true') || metaText.includes('"collapsed": true'),
            };
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toEqual({
          hasMd: true,
          hasMint: true,
          hasPinned: true,
          hasCollapsed: true,
        });

      // Shut down first DayNote process cleanly while preserving profileDir and notesDir
      const reusedProfileDir = session1.profileDir;
      const reusedNotesDir = session1.notesDir;
      await session1.teardown();
      session1 = null;

      // Brief pause to let Windows release any WebView2 profile file handles
      await new Promise((r) => setTimeout(r, 1_000));

      // Phase 2: Relaunch daynote-desktop.exe reusing the exact same profileDir & notesDir
      session2 = await launchIsolatedDayNote({
        profileDir: reusedProfileDir,
        notesDir: reusedNotesDir,
        skipLogoutOnTeardown: true,
        preserveDirsOnTeardown: false,
      });

      const notePage2 = await session2.findWindow(null, 25_000);
      recorder = await startCdpScreencastRecorder(notePage2, { outputMp4Path: videoPath });

      // Verify restored metadata via Tauri IPC matches disk state
      await expect
        .poll(
          async () => {
            return await notePage2.evaluate(async (needle: string) => {
              const internals = (window as unknown as {
                __TAURI_INTERNALS__?: {
                  invoke?: (cmd: string) => Promise<DesktopNoteRecord[]>;
                };
              }).__TAURI_INTERNALS__;
              const notes = (await internals?.invoke?.("list_notes")) || [];
              const target = notes.find((n) => (n.content || "").includes(needle));
              return target
                ? {
                    hasContent: Boolean(target.content?.includes(needle)),
                    color: target.meta?.color || "",
                    pinned: Boolean(target.meta?.pinned),
                    collapsed: Boolean(target.meta?.collapsed),
                  }
                : null;
            }, marker);
          },
          { timeout: 20_000, intervals: [300, 500, 800] }
        )
        .toEqual({
          hasContent: true,
          color: "mint",
          pinned: true,
          collapsed: true,
        });

      // Verify collapsed UI is restored (Expand button visible), then expand and verify Markdown
      const expandBtn2 = notePage2
        .locator('button[aria-label="展开便签"], button[aria-label="Expand note"]')
        .first();
      await expect(expandBtn2, "Expected note window to reopen in collapsed state").toBeVisible({
        timeout: 15_000,
      });

      const collapsedShot = testInfo.outputPath("desktop-restart-collapsed.png");
      await notePage2.screenshot({ path: collapsedShot });
      await testInfo.attach("desktop-restart-collapsed.png", {
        path: collapsedShot,
        contentType: "image/png",
      });

      await expandBtn2.click();
      const editor2 = notePage2.locator(".cm-content").first();
      await expect(editor2).toBeVisible({ timeout: 15_000 });
      await expect(editor2).toContainText(marker);
      await expect(editor2).toContainText("Preserved across reboot");

      // Double-check .md file remains pure Markdown after restart
      const mdFilesAfter = fs
        .readdirSync(reusedNotesDir)
        .filter((name) => name.toLowerCase().endsWith(".md"));
      const matchedFile = mdFilesAfter.find((file) =>
        fs.readFileSync(path.join(reusedNotesDir, file), "utf8").includes(marker)
      );
      expect(matchedFile, "Expected persisted .md file to exist after restart").toBeTruthy();
      const finalMd = fs.readFileSync(path.join(reusedNotesDir, matchedFile!), "utf8");
      expect(finalMd).not.toMatch(/daynote_id|pinned:|window_x|collapsed:/i);

      const expandedShot = testInfo.outputPath("desktop-restart-expanded.png");
      await notePage2.screenshot({ path: expandedShot });
      await testInfo.attach("desktop-restart-expanded.png", {
        path: expandedShot,
        contentType: "image/png",
      });
    } finally {
      if (recorder) {
        const result = await recorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-local-restart.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (session1) {
        await session1.teardown();
      }
      if (session2) {
        await session2.teardown();
      }
      if (preservedRoot) {
        try {
          fs.rmSync(preservedRoot, { recursive: true, force: true });
        } catch {
          // Best-effort cleanup on Windows file locks.
        }
      }
    }
  });
});
