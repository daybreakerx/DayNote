export type UpdateStatusPayload =
  | { status: "idle"; currentVersion: string }
  | { status: "checking"; currentVersion: string }
  | { status: "upToDate"; currentVersion: string }
  | { status: "storeManaged"; currentVersion: string }
  | {
      status: "available";
      currentVersion: string;
      version: string;
      date: string | null;
      body: string | null;
    }
  | {
      status: "downloading";
      currentVersion: string;
      version: string;
      downloaded: number;
      total: number | null;
    }
  | { status: "installing"; currentVersion: string; version: string }
  | { status: "error"; currentVersion: string; message: string };
