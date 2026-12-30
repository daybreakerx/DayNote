import fs from "node:fs";
import path from "node:path";
import { chromium, expect, test } from "@playwright/test";
import { startCdpScreencastRecorder } from "./cdp-recorder";
import { launchIsolatedDayNote, resolveDayNoteDebugBinary, type DayNoteSession } from "./tauri-harness";

const STAGING_CN_ORIGIN = (
  process.env.DAYNOTE_CLOUD_CN_URL || "https://note-test.daybreaker.cn"
).replace(/\/+$/, "");

interface ProvisionedAccount {
  userId: string;
  email: string;
}

interface ProvisionPayload {
  account?: { id?: string; email?: string };
  user?: { id?: string; email?: string };
  userId?: string;
  id?: string;
  email?: string;
}

export function parseProvisionedAccount(
  data: ProvisionPayload,
  fallbackEmail: string
): ProvisionedAccount {
  const userId = data.account?.id || data.user?.id || data.userId || data.id;
  if (!userId) {
    throw new Error(`Unexpected test-lab provision payload: ${JSON.stringify(data)}`);
  }
  return {
    userId,
    email: data.account?.email || data.user?.email || data.email || fallbackEmail,
  };
}

async function provisionTestAccount(
  secret: string,
  runId: string
): Promise<ProvisionedAccount> {
  const email = `qa-${runId}-desktop@e2e.daynote.test`;
  const resp = await fetch(`${STAGING_CN_ORIGIN}/v1/test-lab/accounts`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Test-Lab-Secret": secret,
    },
    body: JSON.stringify({
      email,
      displayName: `QA Desktop ${runId}`,
      preset: "pro_monthly",
    }),
  });
  if (!resp.ok) {
    throw new Error(`Failed to provision test account (${resp.status}): ${await resp.text()}`);
  }
  const data = (await resp.json()) as ProvisionPayload;
  return parseProvisionedAccount(data, email);
}

async function impersonateAccount(
  secret: string,
  userId: string
): Promise<{ accessToken: string; setCookieHeaders: string[] }> {
  const resp = await fetch(`${STAGING_CN_ORIGIN}/v1/test-lab/accounts/${userId}/impersonate`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Test-Lab-Secret": secret,
    },
  });
  if (!resp.ok) {
    throw new Error(`Failed to impersonate account (${resp.status}): ${await resp.text()}`);
  }
  const setCookieHeaders = resp.headers.getSetCookie ? resp.headers.getSetCookie() : [];
  const data = (await resp.json()) as { accessToken?: string; token?: string };
  return {
    accessToken: data.accessToken || data.token || "",
    setCookieHeaders,
  };
}

async function deleteTestAccount(secret: string, userId: string): Promise<void> {
  // Always hard-delete ONLY the per-run test account via /reset; NEVER call /wipe!
  await fetch(`${STAGING_CN_ORIGIN}/v1/test-lab/accounts/${userId}/reset`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Test-Lab-Secret": secret,
    },
    body: JSON.stringify({ mode: "hard_delete", clearTrialHistory: true }),
  }).catch(() => {});
}

async function waitForAuthUrlFile(filePath: string, timeoutMs = 20_000): Promise<string> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (fs.existsSync(filePath)) {
      const content = fs.readFileSync(filePath, "utf8").trim();
      if (content.startsWith("http://") || content.startsWith("https://")) {
        return content;
      }
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timed out waiting for DAYNOTE_E2E_AUTH_URL_FILE at ${filePath}`);
}

test.describe("L3 Real Windows Debug Desktop <-> Staging Web Cross-End Sync", () => {
  test("authenticates via PKCE loopback and syncs notes bidirectionally with Web", async (
    {},
    testInfo
  ) => {
    const testLabSecret = process.env.TEST_LAB_SECRET || "";
    const binaryPath = resolveDayNoteDebugBinary();
    test.skip(!testLabSecret, "TEST_LAB_SECRET is not configured; skipping cloud sync E2E.");
    test.skip(!fs.existsSync(binaryPath), `Debug binary missing at ${binaryPath}`);

    const runId = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    const account = await provisionTestAccount(testLabSecret, runId);
    let session: DayNoteSession | null = null;
    const desktopVideoPath = testInfo.outputPath("desktop-cross-end-sync.mp4");
    let desktopRecorder: Awaited<ReturnType<typeof startCdpScreencastRecorder>> | null = null;
    let webBrowser: Awaited<ReturnType<typeof chromium.launch>> | null = null;

    try {
      session = await launchIsolatedDayNote({ stagingCnOrigin: STAGING_CN_ORIGIN });
      const notePage = await session.findWindow(null, 25_000);
      desktopRecorder = await startCdpScreencastRecorder(notePage, {
        outputMp4Path: desktopVideoPath,
      });

      // 1. Trigger real desktop PKCE login via Tauri IPC (writes auth URL to DAYNOTE_E2E_AUTH_URL_FILE)
      await notePage.evaluate(async () => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        if (!internals?.invoke) {
          throw new Error("Tauri IPC bridge unavailable inside WebView2");
        }
        await internals.invoke("start_cloud_login");
      });

      const authUrlRaw = await waitForAuthUrlFile(session.authUrlFile, 20_000);
      const authUrl = new URL(authUrlRaw);
      const challenge = authUrl.searchParams.get("challenge") || "";
      const state = authUrl.searchParams.get("state") || "";
      const redirectUri = authUrl.searchParams.get("redirect_uri") || "";
      expect(challenge).not.toBe("");
      expect(state).not.toBe("");
      expect(redirectUri).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/callback$/);

      // 2. Impersonate the Staging account & authorize desktop PKCE via real API
      const { accessToken, setCookieHeaders } = await impersonateAccount(
        testLabSecret,
        account.userId
      );
      const authHeaders: Record<string, string> = { "Content-Type": "application/json" };
      if (accessToken) {
        authHeaders.Authorization = `Bearer ${accessToken}`;
      }
      if (setCookieHeaders.length > 0) {
        authHeaders.Cookie = setCookieHeaders.map((c) => c.split(";")[0]).join("; ");
      }

      const authorizeResp = await fetch(`${STAGING_CN_ORIGIN}/v1/auth/desktop/authorize`, {
        method: "POST",
        headers: authHeaders,
        body: JSON.stringify({
          codeChallenge: challenge,
          codeChallengeMethod: "S256",
          state,
          redirectUri,
        }),
      });
      expect(
        authorizeResp.ok,
        `Desktop authorize failed (${authorizeResp.status}): ${authorizeResp.ok ? "" : await authorizeResp.text()}`
      ).toBe(true);
      const authorizeJson = (await authorizeResp.json()) as {
        code?: string;
        callbackUrl?: string;
        redirectUrl?: string;
      };

      const callbackUrl =
        authorizeJson.callbackUrl ||
        authorizeJson.redirectUrl ||
        `${redirectUri}?code=${encodeURIComponent(authorizeJson.code || "")}&state=${encodeURIComponent(state)}`;

      const cbResp = await fetch(callbackUrl);
      expect(cbResp.ok, `Loopback PKCE callback failed: ${cbResp.status}`).toBe(true);

      // 3. Verify Desktop enters authenticated signed-in state
      await expect
        .poll(
          async () => {
            return await notePage.evaluate(async () => {
              const internals = (window as unknown as {
                __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<{ email?: string; status?: string }> };
              }).__TAURI_INTERNALS__;
              const snap = await internals?.invoke?.("get_sync_snapshot");
              return snap?.email || "";
            });
          },
          { timeout: 20_000, intervals: [400, 700, 1000] }
        )
        .toBe(account.email);

      // 4. Desktop writes a unique Markdown note and triggers sync
      const syncMarker = `CrossEndSync-${runId}`;
      const editor = notePage.locator(".cm-content").first();
      await expect(editor).toBeVisible();
      await editor.click();
      await notePage.keyboard.press("Control+A");
      await notePage.keyboard.type(`# ${syncMarker}\n\nInitial content from Windows Desktop`);

      // Toggle local pinned state to explicitly verify pinned stays local-only
      // (zh-CN: "窗口置顶"/"取消置顶", en: "Always on top"/"Unpin window")
      const pinBtn = notePage
        .locator(
          'button[aria-label*="置顶"], button[aria-label*="Always on top"], button[aria-label*="Pin"], button[aria-label*="Unpin"]'
        )
        .first();
      await expect(pinBtn, "Expected desktop pin button to be visible").toBeVisible();
      await pinBtn.click();

      await notePage.waitForTimeout(1200);
      await notePage.evaluate(async () => {
        const internals = (window as unknown as {
          __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<unknown> };
        }).__TAURI_INTERNALS__;
        await internals?.invoke?.("sync_cloud_now").catch(() => {});
      });

      const desktopShot1 = testInfo.outputPath("milestone-1-desktop-pushed.png");
      await notePage.screenshot({ path: desktopShot1 });
      await testInfo.attach("milestone-1-desktop-pushed.png", {
        path: desktopShot1,
        contentType: "image/png",
      });

      // 5. Open a second regular Playwright Chromium browser logged into Staging Web
      webBrowser = await chromium.launch();
      const webContext = await webBrowser.newContext({
        viewport: { width: 1280, height: 800 },
        recordVideo: { dir: testInfo.outputPath("web-videos") },
      });
      const webPage = await webContext.newPage();
      const webImpersonateResp = await webPage.request.post(
        `${STAGING_CN_ORIGIN}/v1/test-lab/accounts/${account.userId}/impersonate`,
        {
          headers: {
            "X-Test-Lab-Secret": testLabSecret,
          },
        }
      );
      expect(
        webImpersonateResp.ok(),
        `Web impersonate failed (${webImpersonateResp.status()}): ${await webImpersonateResp.text()}`
      ).toBe(true);

      await webPage.goto(STAGING_CN_ORIGIN, { waitUntil: "domcontentloaded" });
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
            return await notePage.evaluate(async (marker: string) => {
              const internals = (window as unknown as {
                __TAURI_INTERNALS__?: {
                  invoke?: (cmd: string) => Promise<Array<{ content?: string; meta?: { starred?: boolean; pinned?: boolean } }>>;
                };
              }).__TAURI_INTERNALS__;
              await internals?.invoke?.("sync_cloud_now").catch(() => {});
              const notes = (await internals?.invoke?.("list_notes")) || [];
              const target = notes.find((n) => (n.content || "").includes(marker));
              return {
                hasWebEdit: Boolean(target?.content?.includes(marker)),
                starred: Boolean(target?.meta?.starred),
                pinned: Boolean(target?.meta?.pinned),
              };
            }, webEditMarker);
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

      await webContext.close();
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
      await deleteTestAccount(testLabSecret, account.userId);
    }
  });
});
