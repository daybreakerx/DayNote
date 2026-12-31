import fs from "node:fs";
import path from "node:path";
import { chromium, expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";
import { startCdpScreencastRecorder } from "./cdp-recorder";
import {
  ensureDesktopBinaryOrSkip,
  launchIsolatedDayNote,
  type DayNoteSession,
} from "./tauri-harness";
import {
  DEFAULT_STAGING_CN_ORIGIN,
  ensureTestLabSecretOrSkip,
  parseProvisionedAccount,
  signInDesktopViaPkce,
  TestLabClient,
} from "./test-lab-client";

export { parseProvisionedAccount };

const STAGING_CN_ORIGIN = DEFAULT_STAGING_CN_ORIGIN;

// 16x16 valid solid-color PNG encoded as base64 for ClipboardEvent('paste') image upload E2E.
const SAMPLE_PNG_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGP4sTiFJMQwqmFUw/DVAAA88f8Q7I9ioQAAAABJRU5ErkJggg==";

interface DesktopNoteRecord {
  content?: string;
  meta?: {
    id?: string;
    title?: string;
    color?: string;
    starred?: boolean;
    pinned?: boolean;
  };
}

interface DesktopSyncSnapshot {
  status?: string;
  loggedIn?: boolean;
  email?: string | null;
  conflicts?: Array<{ title?: string; conflictFileName?: string; reason?: string }>;
}

interface DesktopWindowState {
  windowLabel?: string;
  groupId?: string | null;
  pinned?: boolean;
  collapsed?: boolean;
}

function makeRunId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

async function openImpersonatedWebPage(
  secret: string,
  userId: string,
  videoDir: string
): Promise<{ browser: Browser; context: BrowserContext; page: Page }> {
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 1280, height: 800 },
    recordVideo: { dir: videoDir },
  });
  const page = await context.newPage();
  const resp = await page.request.post(
    `${STAGING_CN_ORIGIN}/v1/test-lab/accounts/${userId}/impersonate`,
    {
      headers: {
        "X-Test-Lab-Secret": secret,
      },
    }
  );
  expect(
    resp.ok(),
    `Web impersonate failed (${resp.status()}): ${await resp.text()}`
  ).toBe(true);
  await page.goto(STAGING_CN_ORIGIN, { waitUntil: "domcontentloaded" });
  return { browser, context, page };
}

async function triggerDesktopSyncNow(notePage: Page): Promise<void> {
  await notePage.evaluate(async () => {
    const internals = (window as unknown as {
      __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<unknown> };
    }).__TAURI_INTERNALS__;
    await internals?.invoke?.("sync_cloud_now").catch(() => {});
  });
}

async function listDesktopNotes(notePage: Page): Promise<DesktopNoteRecord[]> {
  return await notePage.evaluate(async () => {
    const internals = (window as unknown as {
      __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<DesktopNoteRecord[]> };
    }).__TAURI_INTERNALS__;
    return (await internals?.invoke?.("list_notes")) || [];
  });
}

async function getDesktopSyncSnapshot(notePage: Page): Promise<DesktopSyncSnapshot> {
  return await notePage.evaluate(async () => {
    const internals = (window as unknown as {
      __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<DesktopSyncSnapshot> };
    }).__TAURI_INTERNALS__;
    return (await internals?.invoke?.("get_sync_snapshot")) || {};
  });
}

async function getDesktopWindowState(
  notePage: Page,
  fallbackNoteId?: string
): Promise<DesktopWindowState | null> {
  return await notePage.evaluate(async (noteId: string | undefined) => {
    const win = window as unknown as {
      __TAURI_INTERNALS__?: {
        invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<DesktopWindowState>;
        metadata?: { currentWindow?: { label?: string } };
      };
    };
    const params = new URLSearchParams(window.location.search);
    const windowLabel =
      params.get("windowLabel") ||
      win.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ||
      noteId ||
      "";
    if (!windowLabel || !win.__TAURI_INTERNALS__?.invoke) return null;
    return await win.__TAURI_INTERNALS__.invoke("get_window_state", { windowLabel });
  }, fallbackNoteId);
}

async function revealWindowHeaderControls(notePage: Page): Promise<void> {
  const moreBtn = notePage
    .locator('button[aria-label="更多选项"], button[aria-label="More options"]')
    .first();
  await expect(moreBtn).toBeVisible({ timeout: 10_000 });
  await moreBtn.hover();
}

function findLocalMdByMarker(notesDir: string, marker: string): { fileName: string; fullPath: string; content: string } | null {
  const mdFiles = fs
    .readdirSync(notesDir)
    .filter((name) => name.toLowerCase().endsWith(".md"));
  for (const fileName of mdFiles) {
    const fullPath = path.join(notesDir, fileName);
    const content = fs.readFileSync(fullPath, "utf8");
    if (content.includes(marker)) {
      return { fileName, fullPath, content };
    }
  }
  return null;
}

test.describe("L3 Real Windows Debug Desktop <-> Staging Web Cross-End Sync", () => {
  test("authenticates via PKCE loopback and syncs notes bidirectionally with Web @golden", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);
    const testLabSecret = ensureTestLabSecretOrSkip(test.skip);

    const runId = makeRunId();
    const client = new TestLabClient({ secret: testLabSecret, origin: STAGING_CN_ORIGIN });
    const account = await client.createAccount({ runId, suffix: "golden" });

    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-cross-end-sync.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;
    let webBrowser: Browser | null = null;

    try {
      session = await launchIsolatedDayNote({ stagingCnOrigin: STAGING_CN_ORIGIN });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      // 1-3. Real desktop PKCE loopback login
      await signInDesktopViaPkce(notePage, session.authUrlFile, client, account);

      // 4. Desktop writes a unique Markdown note and triggers sync
      const syncMarker = `CrossEndSync-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${syncMarker}\n\nInitial content from Windows Desktop`);

      // Toggle local pinned state to explicitly verify pinned stays local-only
      await revealWindowHeaderControls(notePage);
      const pinBtn = notePage
        .locator(
          'button[aria-label*="置顶"], button[aria-label*="Always on top"], button[aria-label*="Pin"], button[aria-label*="Unpin"]'
        )
        .first();
      await expect(pinBtn, "Expected desktop pin button to be visible").toBeVisible();
      await pinBtn.click();

      await notePage.waitForTimeout(1200);
      await triggerDesktopSyncNow(notePage);

      // Verify desktop local pinned did NOT leak to cloud starred before Web toggles star
      const cloudAuth = await client.impersonate(account.userId);
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const desktopNotes = await listDesktopNotes(notePage);
            const localNote = desktopNotes.find((n) => (n.content || "").includes(syncMarker));
            if (!localNote?.meta?.title) return null;
            const cloudNotes = await client.listCloudNotes(cloudAuth);
            const remote = cloudNotes.find((r) => r.title === localNote.meta?.title);
            return remote
              ? {
                  exists: true,
                  remoteStarred: Boolean(remote.starred),
                  remoteHasPinnedField: "pinned" in remote,
                  localPinned: Boolean(localNote.meta.pinned),
                }
              : null;
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toEqual({
          exists: true,
          remoteStarred: false,
          remoteHasPinnedField: false,
          localPinned: true,
        });

      const desktopShot1 = testInfo.outputPath("milestone-1-desktop-pushed.png");
      await notePage.screenshot({ path: desktopShot1 });
      await testInfo.attach("milestone-1-desktop-pushed.png", {
        path: desktopShot1,
        contentType: "image/png",
      });

      // 5. Open Staging Web logged into the same test account
      const web = await openImpersonatedWebPage(
        testLabSecret,
        account.userId,
        testInfo.outputPath("web-videos")
      );
      webBrowser = web.browser;
      const webPage = web.page;

      const syncedNoteItem = webPage.getByText(syncMarker).first();
      await expect(syncedNoteItem).toBeVisible({ timeout: 25_000 });
      await syncedNoteItem.click();

      const webShot = testInfo.outputPath("milestone-2-web-received.png");
      await webPage.screenshot({ path: webShot });
      await testInfo.attach("milestone-2-web-received.png", {
        path: webShot,
        contentType: "image/png",
      });

      // 6. Web edits the note and toggles starred -> verify Desktop receives updated content & starred
      const webEditMarker = `WebEdited-${runId}`;
      const webEditor = webPage.locator(".cm-content, textarea").first();
      await expect(webEditor).toBeVisible({ timeout: 15_000 });
      await webEditor.click();
      await webPage.keyboard.press("End");
      await webPage.keyboard.type(`\n\n${webEditMarker}`);

      const starBtn = webPage
        .locator(
          'main button[aria-label*="星标"], main button[aria-label*="收藏"], main button[aria-label*="Star"]'
        )
        .locator("visible=true")
        .first();
      await expect(starBtn, "Expected web star button to be visible").toBeVisible({ timeout: 10_000 });
      await starBtn.click();
      await webPage.waitForTimeout(1500);

      // Trigger pull on desktop and verify updated content, starred sync, and local-only pinned
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const notes = await listDesktopNotes(notePage);
            const target = notes.find((n) => (n.content || "").includes(webEditMarker));
            return {
              hasWebEdit: Boolean(target?.content?.includes(webEditMarker)),
              starred: Boolean(target?.meta?.starred),
              pinned: Boolean(target?.meta?.pinned),
            };
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toEqual({ hasWebEdit: true, starred: true, pinned: true });

      await expect(editor).toContainText(webEditMarker, { timeout: 15_000 });

      // Confirm local .daynote/meta.json persists pinned: true locally
      const metaPath = path.join(session.notesDir, ".daynote", "meta.json");
      expect(fs.existsSync(metaPath), "Expected .daynote/meta.json to exist after sync").toBe(true);
      const metaJson = JSON.parse(fs.readFileSync(metaPath, "utf8"));
      expect(JSON.stringify(metaJson)).toContain('"pinned":true');

      const desktopShot2 = testInfo.outputPath("milestone-3-desktop-synced-from-web.png");
      await notePage.screenshot({ path: desktopShot2 });
      await testInfo.attach("milestone-3-desktop-synced-from-web.png", {
        path: desktopShot2,
        contentType: "image/png",
      });

      await web.context.close();
    } finally {
      if (desktopRecorder) {
        const result = await desktopRecorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-cross-end-sync.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (webBrowser) {
        await webBrowser.close().catch(() => {});
      }
      if (session) {
        await session.teardown();
      }
      await client.resetAccount(account.userId);
    }
  });

  test("preserves local edits and creates a conflict copy on remote conflict without overwriting local content @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);
    const testLabSecret = ensureTestLabSecretOrSkip(test.skip);

    const runId = makeRunId();
    const client = new TestLabClient({ secret: testLabSecret, origin: STAGING_CN_ORIGIN });
    const account = await client.createAccount({ runId, suffix: "conflict" });

    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-sync-conflict.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;

    try {
      session = await launchIsolatedDayNote({ stagingCnOrigin: STAGING_CN_ORIGIN });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      await signInDesktopViaPkce(notePage, session.authUrlFile, client, account);

      // 1. Create baseline note and sync it to Staging Cloud
      const baseMarker = `ConflictBase-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${baseMarker}\n\nBaseline synced content.`);

      await expect
        .poll(() => Boolean(findLocalMdByMarker(session!.notesDir, baseMarker)), {
          timeout: 15_000,
          intervals: [300, 500, 800],
        })
        .toBe(true);

      await triggerDesktopSyncNow(notePage);

      let remoteNoteId = "";
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const remoteNotes = await client.listAccountNotes(account.userId);
            const desktopNotes = await listDesktopNotes(notePage);
            const localNote = desktopNotes.find((n) => (n.content || "").includes(baseMarker));
            const localTitle = localNote?.meta?.title || "";
            const matched =
              remoteNotes.find((r) => r.title === localTitle) ||
              (remoteNotes.length === 1 ? remoteNotes[0] : undefined);
            if (matched?.id) {
              remoteNoteId = matched.id;
              return true;
            }
            return false;
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toBe(true);

      const desktopNotesBefore = await listDesktopNotes(notePage);
      const localNote = desktopNotesBefore.find((n) => (n.content || "").includes(baseMarker));
      const localNoteId = localNote?.meta?.id || "";
      expect(localNoteId, "Expected local note ID before conflict").not.toBe("");

      // 2. Pause sync to deterministically create concurrent local edit + remote conflict
      await notePage.evaluate(async () => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("set_cloud_sync_enabled", { enabled: false });
      });

      const localDirtyMarker = `LocalDirtyEdit-${runId}`;
      await editor.click();
      await notePage.keyboard.press("End");
      await notePage.keyboard.type(`\n\n${localDirtyMarker}`);

      await expect
        .poll(() => Boolean(findLocalMdByMarker(session!.notesDir, localDirtyMarker)), {
          timeout: 15_000,
          intervals: [300, 500, 800],
        })
        .toBe(true);

      const originalLocalNote = findLocalMdByMarker(session.notesDir, localDirtyMarker);
      expect(originalLocalNote, "Expected original local note .md file to exist before conflict").not.toBeNull();
      const originalLocalPath = originalLocalNote!.fullPath;

      // 3. Inject remote conflict on Staging Cloud (bumps rev & appends Test Lab Conflict marker)
      const conflictInfo = await client.injectNoteConflict(account.userId, remoteNoteId);
      expect(conflictInfo.rev).toBeGreaterThan(conflictInfo.previousRev);

      // 4. First verify active editing_dirty_notes guard defers overwrite while editing
      await notePage.evaluate(async (noteId: string) => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("set_note_editing_dirty", { noteId, dirty: true });
        await internals?.invoke?.("set_cloud_sync_enabled", { enabled: true });
        await internals?.invoke?.("sync_cloud_now").catch(() => {});
      }, localNoteId);

      // While marked dirty, the original local file must remain untouched and no conflict copy created yet
      await notePage.waitForTimeout(1_500);
      const originalDuringDirty = fs.readFileSync(originalLocalPath, "utf8");
      const conflictFilesDuringDirty = fs
        .readdirSync(session.notesDir)
        .filter((name) => name.toLowerCase().endsWith(".md") && /冲突|conflict/i.test(name));
      expect(
        originalDuringDirty,
        "Expected original local file to retain local dirty content while editing_dirty_notes is set"
      ).toContain(localDirtyMarker);
      expect(
        originalDuringDirty,
        "Expected remote conflict marker NOT to overwrite local file while editing_dirty_notes is set"
      ).not.toContain("Test Lab Conflict Injected");
      expect(
        conflictFilesDuringDirty.length,
        "Expected no conflict copy to be created while editing_dirty_notes defers sync"
      ).toBe(0);

      // 5. Clear dirty flag and sync -> verify conflict copy preserves local edit & remote update arrives on original file
      await notePage.evaluate(async (noteId: string) => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("set_note_editing_dirty", { noteId, dirty: false });
        await internals?.invoke?.("sync_cloud_now").catch(() => {});
      }, localNoteId);

      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const mdFiles = fs
              .readdirSync(session!.notesDir)
              .filter((name) => name.toLowerCase().endsWith(".md"));
            const conflictFiles = mdFiles.filter((name) => /冲突|conflict/i.test(name));
            const localPreservedInConflictCopy = conflictFiles.some((name) => {
              const body = fs.readFileSync(path.join(session!.notesDir, name), "utf8");
              return body.includes(localDirtyMarker) && !body.includes("Test Lab Conflict Injected");
            });
            const originalHasRemote =
              fs.existsSync(originalLocalPath) &&
              fs.readFileSync(originalLocalPath, "utf8").includes("Test Lab Conflict Injected");
            const snap = await getDesktopSyncSnapshot(notePage);
            return {
              hasConflictCopy: conflictFiles.length > 0,
              localPreservedInConflictCopy,
              originalHasRemote,
              recordedConflict: (snap.conflicts?.length || 0) > 0,
            };
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toEqual({
          hasConflictCopy: true,
          localPreservedInConflictCopy: true,
          originalHasRemote: true,
          recordedConflict: true,
        });

      const shotPath = testInfo.outputPath("desktop-sync-conflict.png");
      await notePage.screenshot({ path: shotPath });
      await testInfo.attach("desktop-sync-conflict.png", {
        path: shotPath,
        contentType: "image/png",
      });
    } finally {
      if (desktopRecorder) {
        const result = await desktopRecorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-sync-conflict.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (session) {
        await session.teardown();
      }
      await client.resetAccount(account.userId);
    }
  });

  test("syncs note creation, color change (without leaking pinned to starred), and deletion across desktop and Web @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);
    const testLabSecret = ensureTestLabSecretOrSkip(test.skip);

    const runId = makeRunId();
    const client = new TestLabClient({ secret: testLabSecret, origin: STAGING_CN_ORIGIN });
    const account = await client.createAccount({ runId, suffix: "lifecycle" });

    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-sync-lifecycle.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;
    let webBrowser: Browser | null = null;

    try {
      session = await launchIsolatedDayNote({ stagingCnOrigin: STAGING_CN_ORIGIN });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      await signInDesktopViaPkce(notePage, session.authUrlFile, client, account);

      // 1. Create a new note via desktop More Options -> New tab
      const moreBtn = notePage
        .locator('button[aria-label="更多选项"], button[aria-label="More options"]')
        .first();
      await expect(moreBtn).toBeVisible();
      await moreBtn.click();

      const newTabBtn = notePage
        .locator('button:has-text("新建标签页"), button:has-text("New tab")')
        .first();
      await expect(newTabBtn).toBeVisible({ timeout: 10_000 });
      await newTabBtn.click();

      const lifecycleMarker = `SyncLifecycle-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${lifecycleMarker}\n\nCreated on desktop for lifecycle sync.`);

      await expect
        .poll(() => Boolean(findLocalMdByMarker(session!.notesDir, lifecycleMarker)), {
          timeout: 15_000,
          intervals: [300, 500, 800],
        })
        .toBe(true);

      // 2. Change note color to mint & toggle local pinned (must NOT turn into cloud starred)
      await moreBtn.click();
      const mintSwatch = notePage
        .locator('button[aria-label="薄荷"], button[aria-label="Mint"]')
        .first();
      await expect(mintSwatch).toBeVisible({ timeout: 10_000 });
      await mintSwatch.click();
      await notePage.keyboard.press("Escape").catch(() => {});

      await revealWindowHeaderControls(notePage);
      const pinBtn = notePage
        .locator('button[aria-label="窗口置顶"], button[aria-label="Always on top"]')
        .first();
      await expect(pinBtn, "Expected unpinned desktop pin button to be visible").toBeVisible({
        timeout: 10_000,
      });
      await pinBtn.click();
      await expect(
        notePage
          .locator('button[aria-label="取消置顶"], button[aria-label="Unpin window"]')
          .first(),
        "Expected desktop pin button to flip to pinned state after click"
      ).toBeVisible({ timeout: 10_000 });

      await notePage.waitForTimeout(1_000);
      await triggerDesktopSyncNow(notePage);

      // Verify creation, color change, and non-leakage of pinned -> cloud starred via authenticated Cloud API.
      // Note: Step 1 created a 2nd tab in this window (WindowHost::Group), so window-level `pinned`
      // is stored on TabGroupMeta and exposed via `get_window_state`, not on individual NoteMeta.
      const cloudAuth = await client.impersonate(account.userId);
      let createdTitle = "";
      let createdNoteId = "";
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const desktopNotes = await listDesktopNotes(notePage);
            const localCreated = desktopNotes.find((n) =>
              (n.content || "").includes(lifecycleMarker)
            );
            if (!localCreated?.meta?.title) return null;
            createdTitle = localCreated.meta.title;
            createdNoteId = localCreated.meta.id || "";
            const windowState = await getDesktopWindowState(notePage, createdNoteId || undefined);
            const cloudNotes = await client.listCloudNotes(cloudAuth);
            const remote = cloudNotes.find((r) => r.title === createdTitle);
            return remote
              ? {
                  exists: true,
                  color: remote.color,
                  remoteStarred: Boolean(remote.starred),
                  remoteHasPinnedField: "pinned" in remote,
                  localStarred: Boolean(localCreated.meta.starred),
                  localPinned: Boolean(windowState?.pinned),
                }
              : null;
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toEqual({
          exists: true,
          color: "mint",
          remoteStarred: false,
          remoteHasPinnedField: false,
          localStarred: false,
          localPinned: true,
        });

      // Confirm .daynote/meta.json persists pinned: true on the hosting tab group (multi-tab window state)
      const metaPath = path.join(session.notesDir, ".daynote", "meta.json");
      const metaJson = JSON.parse(fs.readFileSync(metaPath, "utf8")) as {
        groups?: Array<{ noteIds?: string[]; pinned?: boolean }>;
      };
      const hostingGroup = (metaJson.groups || []).find(
        (g) => createdNoteId !== "" && (g.noteIds || []).includes(createdNoteId)
      );
      expect(
        hostingGroup?.pinned,
        "Expected hosting tab group in .daynote/meta.json to persist pinned: true"
      ).toBe(true);

      // Verify Web shows the created note
      const web = await openImpersonatedWebPage(
        testLabSecret,
        account.userId,
        testInfo.outputPath("web-videos-lifecycle")
      );
      webBrowser = web.browser;
      const webPage = web.page;

      await expect(webPage.getByText(lifecycleMarker).first()).toBeVisible({ timeout: 25_000 });

      // 3. Delete the created note on desktop (two-click custom confirm, zero window.confirm)
      await moreBtn.click();
      const deleteBtn = notePage
        .locator('button:has-text("删除便签"), button:has-text("Delete note")')
        .first();
      await expect(deleteBtn).toBeVisible({ timeout: 10_000 });
      await deleteBtn.click();

      const confirmDeleteBtn = notePage
        .locator('button:has-text("再次点击确认删除"), button:has-text("Click again to confirm delete")')
        .first();
      await expect(confirmDeleteBtn).toBeVisible({ timeout: 10_000 });
      await confirmDeleteBtn.click();

      // Verify deletion propagates to cloud and Web
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const remoteNotes = await client.listAccountNotes(account.userId);
            return remoteNotes.some((r) => r.title === createdTitle);
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toBe(false);

      await webPage.reload({ waitUntil: "domcontentloaded" });
      await expect(webPage.getByText(lifecycleMarker)).toHaveCount(0, { timeout: 15_000 });

      await web.context.close();
    } finally {
      if (desktopRecorder) {
        const result = await desktopRecorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-sync-lifecycle.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (webBrowser) {
        await webBrowser.close().catch(() => {});
      }
      if (session) {
        await session.teardown();
      }
      await client.resetAccount(account.userId);
    }
  });

  test("uploads pasted PNG via ClipboardEvent('paste') and renders image with naturalWidth > 0 on Web @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);
    const testLabSecret = ensureTestLabSecretOrSkip(test.skip);

    const runId = makeRunId();
    const client = new TestLabClient({ secret: testLabSecret, origin: STAGING_CN_ORIGIN });
    const account = await client.createAccount({ runId, suffix: "paste-img" });

    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-sync-paste-image.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;
    let webBrowser: Browser | null = null;

    try {
      session = await launchIsolatedDayNote({ stagingCnOrigin: STAGING_CN_ORIGIN });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      await signInDesktopViaPkce(notePage, session.authUrlFile, client, account);

      const pasteMarker = `PasteImgSync-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${pasteMarker}\n\nPasted image:\n\n`);

      // Dispatch a synthetic PNG ClipboardEvent('paste') inside WebView2 to trigger savePastedImage
      const dispatched = await notePage.evaluate((pngBase64: string) => {
        const cmContent = document.querySelector(".cm-content") as HTMLElement | null;
        if (!cmContent) return false;
        cmContent.focus();

        const binary = atob(pngBase64);
        const bytes = new Uint8Array(binary.length);
        for (let i = 0; i < binary.length; i += 1) {
          bytes[i] = binary.charCodeAt(i);
        }
        const file = new File([bytes], "e2e-paste.png", { type: "image/png" });
        const dt = new DataTransfer();
        dt.items.add(file);

        const pasteEvent = new ClipboardEvent("paste", {
          bubbles: true,
          cancelable: true,
          clipboardData: dt,
        });
        cmContent.dispatchEvent(pasteEvent);
        return true;
      }, SAMPLE_PNG_BASE64);
      expect(dispatched).toBe(true);

      // Verify local assets/ image file is created and referenced in the .md file
      const assetsDir = path.join(session.notesDir, "assets");
      await expect
        .poll(
          () => {
            if (!fs.existsSync(assetsDir)) return false;
            const assetFiles = fs.readdirSync(assetsDir);
            if (assetFiles.length === 0) return false;
            const localMd = findLocalMdByMarker(session!.notesDir, pasteMarker);
            return Boolean(localMd?.content.includes("assets/"));
          },
          { timeout: 20_000, intervals: [300, 500, 800] }
        )
        .toBe(true);

      // Sync desktop note + uploaded WebP asset to Staging Cloud
      await notePage.waitForTimeout(1_000);
      await triggerDesktopSyncNow(notePage);

      const web = await openImpersonatedWebPage(
        testLabSecret,
        account.userId,
        testInfo.outputPath("web-videos-paste-img")
      );
      webBrowser = web.browser;
      const webPage = web.page;

      // Retry sync while waiting for note to appear on Web
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const visible = await webPage.getByText(pasteMarker).first().isVisible().catch(() => false);
            if (!visible) {
              await webPage.reload({ waitUntil: "domcontentloaded" });
              return await webPage.getByText(pasteMarker).first().isVisible().catch(() => false);
            }
            return true;
          },
          { timeout: 30_000, intervals: [1000, 1500, 2000] }
        )
        .toBe(true);

      await webPage.getByText(pasteMarker).first().click();

      // Verify the synced image renders in Web editor with naturalWidth > 0 (ignoring .cm-widgetBuffer)
      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            return await webPage.evaluate(() => {
              const imgs = Array.from(document.querySelectorAll("main img")).filter(
                (el) => !el.classList.contains("cm-widgetBuffer")
              ) as HTMLImageElement[];
              return imgs.some((img) => img.complete && img.naturalWidth > 0);
            });
          },
          { timeout: 30_000, intervals: [800, 1200, 1500] }
        )
        .toBe(true);

      const webImgShot = testInfo.outputPath("web-synced-pasted-image.png");
      await webPage.screenshot({ path: webImgShot });
      await testInfo.attach("web-synced-pasted-image.png", {
        path: webImgShot,
        contentType: "image/png",
      });

      await web.context.close();
    } finally {
      if (desktopRecorder) {
        const result = await desktopRecorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-sync-paste-image.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (webBrowser) {
        await webBrowser.close().catch(() => {});
      }
      if (session) {
        await session.teardown();
      }
      await client.resetAccount(account.userId);
    }
  });

  test("stops syncing after logout while keeping local .md files intact @full", async (
    {},
    testInfo
  ) => {
    ensureDesktopBinaryOrSkip(test.skip);
    const testLabSecret = ensureTestLabSecretOrSkip(test.skip);

    const runId = makeRunId();
    const client = new TestLabClient({ secret: testLabSecret, origin: STAGING_CN_ORIGIN });
    const account = await client.createAccount({ runId, suffix: "logout" });

    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-sync-logout.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;
    let webBrowser: Browser | null = null;

    try {
      session = await launchIsolatedDayNote({
        stagingCnOrigin: STAGING_CN_ORIGIN,
      });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      await signInDesktopViaPkce(notePage, session.authUrlFile, client, account);

      // 1. Write and sync baseline note before logout
      const beforeLogoutMarker = `BeforeLogout-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${beforeLogoutMarker}\n\nSynced before logout.`);

      await expect
        .poll(() => Boolean(findLocalMdByMarker(session!.notesDir, beforeLogoutMarker)), {
          timeout: 15_000,
          intervals: [300, 500, 800],
        })
        .toBe(true);

      await expect
        .poll(
          async () => {
            await triggerDesktopSyncNow(notePage);
            const remoteNotes = await client.listAccountNotes(account.userId);
            return remoteNotes.length > 0;
          },
          { timeout: 25_000, intervals: [500, 1000, 1500] }
        )
        .toBe(true);

      // 2. Log out from desktop cloud sync
      await notePage.evaluate(async () => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("logout_cloud");
      });

      await expect
        .poll(
          async () => {
            const snap = await getDesktopSyncSnapshot(notePage);
            return { loggedIn: Boolean(snap.loggedIn), status: snap.status || "" };
          },
          { timeout: 15_000, intervals: [300, 500, 800] }
        )
        .toEqual({ loggedIn: false, status: "logged_out" });

      // 3. Verify local .md remains intact after logout
      const intactBeforeEdit = findLocalMdByMarker(session.notesDir, beforeLogoutMarker);
      expect(intactBeforeEdit, "Expected local .md to remain intact after logout").not.toBeNull();

      // 4. Edit note offline after logout -> verify local .md saves cleanly
      const afterLogoutMarker = `AfterLogoutLocalOnly-${runId}`;
      await editor.click();
      await notePage.keyboard.press("End");
      await notePage.keyboard.type(`\n\n${afterLogoutMarker}`);

      await expect
        .poll(() => Boolean(findLocalMdByMarker(session!.notesDir, afterLogoutMarker)), {
          timeout: 15_000,
          intervals: [300, 500, 800],
        })
        .toBe(true);

      // Wait briefly and verify Web does NOT receive the post-logout local edit
      await notePage.waitForTimeout(3_000);

      const web = await openImpersonatedWebPage(
        testLabSecret,
        account.userId,
        testInfo.outputPath("web-videos-logout")
      );
      webBrowser = web.browser;
      const webPage = web.page;

      const noteItem = webPage.getByText(beforeLogoutMarker).first();
      await expect(noteItem).toBeVisible({ timeout: 25_000 });
      await noteItem.click();

      const webEditor = webPage.locator(".cm-content, textarea").first();
      await expect(webEditor).toContainText("Synced before logout.", { timeout: 15_000 });
      await expect(webEditor).not.toContainText(afterLogoutMarker);

      // Confirm local .md still holds both markers intact
      const finalLocal = findLocalMdByMarker(session.notesDir, afterLogoutMarker);
      expect(finalLocal).not.toBeNull();
      expect(finalLocal!.content).toContain(beforeLogoutMarker);

      await web.context.close();
    } finally {
      if (desktopRecorder) {
        const result = await desktopRecorder.stop();
        if (result.mode === "mp4" && fs.existsSync(result.outputPath)) {
          await testInfo.attach("desktop-sync-logout.mp4", {
            path: result.outputPath,
            contentType: "video/mp4",
          });
        }
      }
      if (webBrowser) {
        await webBrowser.close().catch(() => {});
      }
      if (session) {
        await session.teardown();
      }
      await client.resetAccount(account.userId);
    }
  });
});
