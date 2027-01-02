export type UpdateStatusPayload =
  | {
      status: "idle";
      currentVersion: string;
      lastCheckedAt?: string | null;
    }
  | {
      status: "checking";
      currentVersion: string;
      lastCheckedAt?: string | null;
    }
  | {
      status: "upToDate";
      currentVersion: string;
      lastCheckedAt?: string | null;
    }
  | {
      status: "storeManaged";
      currentVersion: string;
      lastCheckedAt?: string | null;
    }
  | {
      status: "available";
      currentVersion: string;
      version: string;
      date: string | null;
      body: string | null;
      lastCheckedAt?: string | null;
    }
  | {
      status: "downloading";
      currentVersion: string;
      version: string;
      downloaded: number;
      total: number | null;
      lastCheckedAt?: string | null;
    }
  | {
      status: "readyToInstall";
      currentVersion: string;
      version: string;
      date: string | null;
      body: string | null;
      lastCheckedAt?: string | null;
    }
  | {
      status: "installing";
      currentVersion: string;
      version: string;
      lastCheckedAt?: string | null;
    }
  | {
      status: "error";
      currentVersion: string;
      message: string;
      canRetryDownload?: boolean;
      lastCheckedAt?: string | null;
    };

export function isPrereleaseVersion(version: string | null | undefined): boolean {
  const v = version?.trim();
  return Boolean(v && v.includes("-"));
}

export function formatPrereleaseBadge(version: string | null | undefined): "RC" | "Beta" | null {
  const trimmed = version?.trim();
  if (!trimmed?.includes("-")) return null;
  const prerelease = trimmed.split("-").slice(1).join("-").toLowerCase();
  if (prerelease.startsWith("rc")) return "RC";
  return "Beta";
}

export function isUpdateVersionSkipped(
  version: string | null | undefined,
  skippedVersion: string | null | undefined
): boolean {
  const v = version?.trim();
  const s = skippedVersion?.trim();
  return Boolean(v && s && v === s);
}

export function shouldShowAboutUpdateDot(
  status: UpdateStatusPayload | null,
  skippedVersion?: string | null
): boolean {
  if (!status) return false;
  if (status.status === "readyToInstall") return true;
  if (status.status === "available") {
    return !isUpdateVersionSkipped(status.version, skippedVersion);
  }
  return false;
}
