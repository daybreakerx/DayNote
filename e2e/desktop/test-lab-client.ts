import fs from "node:fs";
import type { Page } from "@playwright/test";
import { expect } from "@playwright/test";
import { isDesktopStrictMode } from "./tauri-harness";

export const DEFAULT_STAGING_CN_ORIGIN = (
  process.env.DAYNOTE_CLOUD_CN_URL || "https://note-test.daybreaker.cn"
).replace(/\/+$/, "");

export interface ProvisionedAccount {
  userId: string;
  email: string;
}

export interface ProvisionPayload {
  account?: { id?: string; email?: string };
  user?: { id?: string; email?: string };
  userId?: string;
  id?: string;
  email?: string;
}

export interface ImpersonationResult {
  accessToken: string;
  setCookieHeaders: string[];
}

export interface TestLabNoteSummary {
  id: string;
  title: string;
  color: string;
  rev: number;
  syncSeq: number;
  updatedAt: string;
}

export interface CloudNoteMeta {
  id: string;
  title: string;
  color: string;
  starred: boolean;
  mcpVisible?: boolean;
  rev: number;
  syncSeq: number;
  updatedAt: string;
  [key: string]: unknown;
}

export interface TestLabConflictResult {
  noteId: string;
  title: string;
  previousRev: number;
  rev: number;
  prevCursor: number;
  syncSeq: number;
}

export interface CreateAccountOptions {
  runId: string;
  suffix?: string;
  preset?: string;
  displayName?: string;
}

export interface ResetAccountOptions {
  mode?: "hard_delete" | "soft_reset";
  clearTrialHistory?: boolean;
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

/**
 * Ensures `TEST_LAB_SECRET` is present before running cloud-backed L3 tests.
 * In strict mode (`E2E_STRICT=true`), throws immediately to prevent silent skips.
 */
export function ensureTestLabSecretOrSkip(
  skipFn: (condition: boolean, description: string) => void,
  env: NodeJS.ProcessEnv = process.env
): string {
  const secret = String(env.TEST_LAB_SECRET || "").trim();
  if (!secret) {
    const message = "TEST_LAB_SECRET is not configured; required for L3 cloud sync E2E.";
    if (isDesktopStrictMode(env)) {
      throw new Error(`[E2E_STRICT] ${message}`);
    }
    skipFn(true, message);
  }
  return secret;
}

export async function waitForAuthUrlFile(filePath: string, timeoutMs = 20_000): Promise<string> {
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

export class TestLabClient {
  readonly origin: string;
  private readonly secret: string;

  constructor(options: { secret: string; origin?: string }) {
    const trimmedSecret = options.secret.trim();
    if (!trimmedSecret) {
      throw new Error("TestLabClient requires a non-empty TEST_LAB_SECRET.");
    }
    this.secret = trimmedSecret;
    this.origin = (options.origin || DEFAULT_STAGING_CN_ORIGIN).replace(/\/+$/, "");
  }

  private get headers(): Record<string, string> {
    return {
      "Content-Type": "application/json",
      "X-Test-Lab-Secret": this.secret,
    };
  }

  async createAccount(options: CreateAccountOptions): Promise<ProvisionedAccount> {
    const suffix = options.suffix || "desktop";
    const email = `qa-${options.runId}-${suffix}@e2e.daynote.test`;
    const resp = await fetch(`${this.origin}/v1/test-lab/accounts`, {
      method: "POST",
      headers: this.headers,
      body: JSON.stringify({
        email,
        displayName: options.displayName || `QA Desktop ${options.runId}`,
        preset: options.preset || "pro_monthly",
      }),
    });
    if (!resp.ok) {
      throw new Error(`Failed to provision test account (${resp.status}): ${await resp.text()}`);
    }
    const data = (await resp.json()) as ProvisionPayload;
    return parseProvisionedAccount(data, email);
  }

  async impersonate(userId: string): Promise<ImpersonationResult> {
    const resp = await fetch(`${this.origin}/v1/test-lab/accounts/${userId}/impersonate`, {
      method: "POST",
      headers: this.headers,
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

  /**
   * Always resets/hard-deletes ONLY the per-run test account via /reset; NEVER calls /wipe.
   */
  async resetAccount(userId: string, options: ResetAccountOptions = {}): Promise<void> {
    await fetch(`${this.origin}/v1/test-lab/accounts/${userId}/reset`, {
      method: "POST",
      headers: this.headers,
      body: JSON.stringify({
        mode: options.mode || "hard_delete",
        clearTrialHistory: options.clearTrialHistory ?? true,
      }),
    }).catch(() => {});
  }

  async listAccountNotes(userId: string): Promise<TestLabNoteSummary[]> {
    const resp = await fetch(`${this.origin}/v1/test-lab/accounts/${userId}/notes`, {
      method: "GET",
      headers: this.headers,
    });
    if (!resp.ok) {
      throw new Error(`Failed to list test-lab notes (${resp.status}): ${await resp.text()}`);
    }
    const data = (await resp.json()) as { notes?: TestLabNoteSummary[] };
    return Array.isArray(data.notes) ? data.notes : [];
  }

  async injectNoteConflict(userId: string, noteId: string): Promise<TestLabConflictResult> {
    const resp = await fetch(
      `${this.origin}/v1/test-lab/accounts/${userId}/notes/${noteId}/conflict`,
      {
        method: "POST",
        headers: this.headers,
      }
    );
    if (!resp.ok) {
      throw new Error(`Failed to inject note conflict (${resp.status}): ${await resp.text()}`);
    }
    const data = (await resp.json()) as { conflict?: TestLabConflictResult };
    if (!data.conflict) {
      throw new Error(`Unexpected conflict response payload: ${JSON.stringify(data)}`);
    }
    return data.conflict;
  }

  private buildUserAuthHeaders(auth: ImpersonationResult): Record<string, string> {
    const authHeaders: Record<string, string> = { "Content-Type": "application/json" };
    if (auth.accessToken) {
      authHeaders.Authorization = `Bearer ${auth.accessToken}`;
    }
    if (auth.setCookieHeaders.length > 0) {
      authHeaders.Cookie = auth.setCookieHeaders.map((c) => c.split(";")[0]).join("; ");
    }
    return authHeaders;
  }

  /**
   * Lists notes via the authenticated user API (`GET /v1/notes?fields=meta`), which returns
   * cloud-authoritative metadata fields including `starred` (not exposed on Test Lab summary route).
   */
  async listCloudNotes(auth: ImpersonationResult): Promise<CloudNoteMeta[]> {
    const resp = await fetch(`${this.origin}/v1/notes?fields=meta`, {
      method: "GET",
      headers: this.buildUserAuthHeaders(auth),
    });
    if (!resp.ok) {
      throw new Error(`Failed to list cloud notes (${resp.status}): ${await resp.text()}`);
    }
    const data = (await resp.json()) as { notes?: CloudNoteMeta[] };
    return Array.isArray(data.notes) ? data.notes : [];
  }

  async authorizeDesktopPkce(
    auth: ImpersonationResult,
    params: { codeChallenge: string; state: string; redirectUri: string }
  ): Promise<string> {
    const authHeaders = this.buildUserAuthHeaders(auth);

    const authorizeResp = await fetch(`${this.origin}/v1/auth/desktop/authorize`, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify({
        codeChallenge: params.codeChallenge,
        codeChallengeMethod: "S256",
        state: params.state,
        redirectUri: params.redirectUri,
      }),
    });
    if (!authorizeResp.ok) {
      throw new Error(
        `Desktop authorize failed (${authorizeResp.status}): ${await authorizeResp.text()}`
      );
    }
    const authorizeJson = (await authorizeResp.json()) as {
      code?: string;
      callbackUrl?: string;
      redirectUrl?: string;
    };

    return (
      authorizeJson.callbackUrl ||
      authorizeJson.redirectUrl ||
      `${params.redirectUri}?code=${encodeURIComponent(authorizeJson.code || "")}&state=${encodeURIComponent(params.state)}`
    );
  }
}

export async function signInDesktopViaPkce(
  notePage: Page,
  authUrlFile: string,
  client: TestLabClient,
  account: ProvisionedAccount
): Promise<void> {
  // Remove stale auth-url file if reusing a directory
  if (fs.existsSync(authUrlFile)) {
    fs.rmSync(authUrlFile, { force: true });
  }

  await notePage.evaluate(async () => {
    const internals = (window as unknown as {
      __TAURI_INTERNALS__?: {
        invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
      };
    }).__TAURI_INTERNALS__;
    if (!internals?.invoke) {
      throw new Error("Tauri IPC bridge unavailable inside WebView2");
    }
    await internals.invoke("start_cloud_login");
  });

  const authUrlRaw = await waitForAuthUrlFile(authUrlFile, 20_000);
  const authUrl = new URL(authUrlRaw);
  const challenge = authUrl.searchParams.get("challenge") || "";
  const state = authUrl.searchParams.get("state") || "";
  const redirectUri = authUrl.searchParams.get("redirect_uri") || "";
  expect(challenge).not.toBe("");
  expect(state).not.toBe("");
  expect(redirectUri).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/callback$/);

  const auth = await client.impersonate(account.userId);
  const callbackUrl = await client.authorizeDesktopPkce(auth, {
    codeChallenge: challenge,
    state,
    redirectUri,
  });

  const cbResp = await fetch(callbackUrl);
  expect(cbResp.ok, `Loopback PKCE callback failed: ${cbResp.status}`).toBe(true);

  await expect
    .poll(
      async () => {
        return await notePage.evaluate(async () => {
          const internals = (window as unknown as {
            __TAURI_INTERNALS__?: {
              invoke?: (cmd: string) => Promise<{ email?: string; status?: string }>;
            };
          }).__TAURI_INTERNALS__;
          const snap = await internals?.invoke?.("get_sync_snapshot");
          return snap?.email || "";
        });
      },
      { timeout: 20_000, intervals: [400, 700, 1000] }
    )
    .toBe(account.email);
}
