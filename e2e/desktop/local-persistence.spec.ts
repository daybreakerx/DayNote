import fs from "node:fs";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { startCdpScreencastRecorder } from "./cdp-recorder";
import { launchIsolatedDayNote, resolveDayNoteDebugBinary } from "./tauri-harness";

test.describe("L3 Desktop Offline Local Persistence", () => {
  test("writes pure unmodified Markdown to DAYNOTE_DIR and metadata to .daynote/meta.json", async (
    _fixtures,
    testInfo
  ) => {
    const binaryPath = resolveDayNoteDebugBinary();
    test.skip(!fs.existsSync(binaryPath), `Debug binary missing at ${binaryPath}`);

    const session = await launchIsolatedDayNote();
    const videoPath = testInfo.outputPath("desktop-local-persistence.mp4");
    let recorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;

    try {
      const notePage = await session.findWindow(null, 25_000);
      recorder = await startCdpScreencastRecorder(notePage, { outputMp4Path: videoPath });

      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible({ timeout: 15_000 });

      const marker = `DayNote L3 Pure Markdown ${Date.now()}`;
      const expectedMarkdown = `# ${marker}\n\n- Plain item\n- **Bold item**`;

      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(expectedMarkdown);

      // Wait for debounced disk flush into DAYNOTE_DIR
      let matchedMdPath = "";
      let matchedMdContent = "";
      await expect
        .poll(
          () => {
            const mdFiles = fs
              .readdirSync(session.notesDir)
              .filter((name) => name.toLowerCase().endsWith(".md"));
            for (const file of mdFiles) {
              const full = path.join(session.notesDir, file);
              const content = fs.readFileSync(full, "utf8");
              if (content.includes(marker)) {
                matchedMdPath = full;
                matchedMdContent = content;
                return true;
              }
            }
            return false;
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toBe(true);

      // Pure Markdown check: zero private DayNote metadata injected into .md
      expect(matchedMdPath).not.toBe("");
      expect(matchedMdContent).toContain(marker);
      expect(matchedMdContent).not.toMatch(/daynote_id|pinned:|window_x|collapsed:/i);

      // External metadata check: .daynote/meta.json stores color & window geometry
      const metaPath = path.join(session.notesDir, ".daynote", "meta.json");
      expect(fs.existsSync(metaPath), "Expected .daynote/meta.json to exist").toBe(true);
      const metaRaw = JSON.parse(fs.readFileSync(metaPath, "utf8"));
      expect(JSON.stringify(metaRaw)).toMatch(/color|x|y|width|height/i);

      const shotPath = testInfo.outputPath("desktop-local-persistence.png");
      await notePage.screenshot({ path: shotPath });
      await testInfo.attach("desktop-local-persistence.png", {
        path: shotPath,
        contentType: "image/png",
      });
    } finally {
      if (recorder) {
        const result = await recorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-local-persistence.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      await session.teardown();
    }
  });
});
