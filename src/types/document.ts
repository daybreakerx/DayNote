export interface DocumentSnapshot {
  windowLabel: string;
  filePath: string;
  fileName: string;
  parentDir: string;
  content: string;
  readOnly: boolean;
}

export interface DocumentSaveResult {
  savedAt: string;
  contentHash: string;
}

export interface DocumentExternalChangePayload {
  windowLabel: string;
  content: string | null;
  deleted: boolean;
}

export interface DocumentSaveImageResult {
  relPath: string;
  fileName: string;
}
