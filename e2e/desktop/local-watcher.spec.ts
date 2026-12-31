import fs from "node:fs";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { startCdpScreencastRecorder } from "./cdp-recorder";
import { ensureDesktopBinaryOrSkip, launchIsolatedDayNote } from "./tauri-harness";

interface DesktopNoteRecord {
  content?: string;
  meta?: {
    id?: string;
    title?: string;
  };
}

test.describe("L3 Desktop External File Watcher", () => {
  test("reflects external fs create, modify, and delete of DAYNOTE_DIR/*.md in real time @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);

    const session = await launchIsolatedDayNote({ skipLogoutOnTeardown: true });
    const videoPath = testInfo.outputPath("desktop-local-watcher.mp4");
    let recorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;

    try {
      const notePage = await session.findWindow(null, 25_000);
      recorder = await startCdpScreencastRecorder(notePage, { outputMp4Path: videoPath });

      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible({ timeout: 15_000 });

      // 1. Seed initial note via UI so we know its exact .md filename on disk
      const initialMarker = `WatcherBase-${Date.now()}`;
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${initialMarker}\n\nOriginal desktop body.`);

      let activeMdPath = "";
      await expect
        .poll(
          () => {
            const mdFiles = fs
              .readdirSync(session.notesDir)
              .filter((name) => name.toLowerCase().endsWith(".md"));
            for (const file of mdFiles) {
              const full = path.join(session.notesDir, file);
              if (fs.readFileSync(full, "utf8").includes(initialMarker)) {
                activeMdPath = full;
                return true;
              }
            }
            return false;
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toBe(true);

      // Wait past INTERNAL_WRITE_SUPPRESS_MS (600ms) so external fs change is not suppressed
      await notePage.waitForTimeout(1_000);

      // 2. External MODIFY of the open note's .md file -> verify live editor UI refresh
      const modifiedMarker = `WatcherExternalEdit-${Date.now()}`;
      fs.writeFileSync(
        activeMdPath,
        `# ${initialMarker}\n\n${modifiedMarker}\n\nUpdated directly via fs.`,
        "utf8"
      );

      await expect(editor).toContainText(modifiedMarker, { timeout: 15_000 });

      const modifiedShot = testInfo.outputPath("desktop-watcher-modified.png");
      await notePage.screenshot({ path: modifiedShot });
      await testInfo.attach("desktop-watcher-modified.png", {
        path: modifiedShot,
        contentType: "image/png",
      });

      // 3. External CREATE of a new .md file in DAYNOTE_DIR -> verify watcher indexes it & UI can open it
      const externalTitle = `WatcherExternalNew-${Date.now()}`;
      const externalBodyMarker = `ExternalNewBody-${Date.now()}`;
      const externalFilePath = path.join(session.notesDir, `${externalTitle}.md`);
      fs.writeFileSync(
        externalFilePath,
        `# ${externalTitle}\n\n${externalBodyMarker}`,
        "utf8"
      );

      let externalNoteId = "";
      await expect
        .poll(
          async () => {
            const notes = await notePage.evaluate(async () => {
              const internals = (window as unknown as {
                __TAURI_INTERNALS__?: {
                  invoke?: (cmd: string) => Promise<DesktopNoteRecord[]>;
                };
              }).__TAURI_INTERNALS__;
              return (await internals?.invoke?.("list_notes")) || [];
            });
            const found = notes.find(
              (n) =>
                n.meta?.title === externalTitle || (n.content || "").includes(externalBodyMarker)
            );
            if (found?.meta?.id) {
              externalNoteId = found.meta.id;
              return true;
            }
            return false;
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toBe(true);

      // Focus/open the externally created note in a desktop window and confirm UI renders its content
      await notePage.evaluate(async (noteId: string) => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: {
            invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
          };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("tray_focus_note", { noteId });
      }, externalNoteId);

      // Locate the opened window page containing the external note body
      let externalPageFound = false;
      await expect
        .poll(
          async () => {
            const pages = session.browser.contexts().flatMap((ctx) => ctx.pages());
            for (const p of pages) {
              const text = await p
                .locator(".cm-content")
                .first()
                .textContent({ timeout: 500 })
                .catch(() => "");
              if (text && text.includes(externalBodyMarker)) {
                externalPageFound = true;
                return true;
              }
            }
            return false;
          },
          { timeout: 15_000, intervals: [400, 600, 800] }
        )
        .toBe(true);
      expect(externalPageFound).toBe(true);

      // 4. External DELETE of the externally created .md file -> verify watcher removes it & closes its window
      fs.unlinkSync(externalFilePath);

      await expect
        .poll(
          async () => {
            const notes = await notePage.evaluate(async () => {
              const internals = (window as unknown as {
                __TAURI_INTERNALS__?: {
                  invoke?: (cmd: string) => Promise<DesktopNoteRecord[]>;
                };
              }).__TAURI_INTERNALS__;
              return (await internals?.invoke?.("list_notes")) || [];
            });
            return notes.some((n) => n.meta?.id === externalNoteId || n.meta?.title === externalTitle);
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toBe(false);

      // Confirm the original note window is still alive and unaffected
      await expect(editor).toContainText(modifiedMarker);
    } finally {
      if (recorder) {
        const result = await recorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-local-watcher.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      await session.teardown();
    }
  });
});
