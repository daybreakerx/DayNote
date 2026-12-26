export const MAX_PASTE_IMAGE_LONG_EDGE = 2560;
export const PASTE_IMAGE_WEBP_QUALITY = 0.82;
export const CLOUD_SYNC_MAX_ASSET_BYTES = 5 * 1024 * 1024;
export const MAX_LOCAL_IMAGE_BYTES = 20 * 1024 * 1024;
export const MAX_IMAGE_PASTE_CONCURRENCY = 2;

export class ImageTooLargeError extends Error {
  readonly sizeBytes: number;
  readonly limitBytes: number;

  constructor(sizeBytes: number, limitBytes = MAX_LOCAL_IMAGE_BYTES) {
    super(`Image size ${sizeBytes} exceeds local limit ${limitBytes}`);
    this.name = "ImageTooLargeError";
    this.sizeBytes = sizeBytes;
    this.limitBytes = limitBytes;
  }
}

export class SvgImageUnsupportedError extends Error {
  constructor() {
    super("SVG images are not supported for inline preview");
    this.name = "SvgImageUnsupportedError";
  }
}

export function validateLocalImageFileSize(
  sizeBytes: number,
  limitBytes = MAX_LOCAL_IMAGE_BYTES
): void {
  if (sizeBytes > limitBytes) {
    throw new ImageTooLargeError(sizeBytes, limitBytes);
  }
}

let activeImagePasteTasks = 0;
const imagePasteWaitQueue: Array<() => void> = [];

/**
 * Limits concurrent image decode / transcode / save operations to avoid OOM spikes
 * when dropping or pasting many large images at once.
 */
export async function runWithImagePasteLimit<T>(
  task: () => Promise<T>,
  maxConcurrency = MAX_IMAGE_PASTE_CONCURRENCY
): Promise<T> {
  if (activeImagePasteTasks >= maxConcurrency) {
    await new Promise<void>((resolve) => {
      imagePasteWaitQueue.push(resolve);
    });
  }
  activeImagePasteTasks += 1;
  try {
    return await task();
  } finally {
    activeImagePasteTasks -= 1;
    const next = imagePasteWaitQueue.shift();
    if (next) next();
  }
}

export interface PreparedPastedImage {
  mimeType: string;
  bytes: Uint8Array;
  exceedsCloudLimit: boolean;
  isLocalOnlyFormat: boolean;
}

export function computeScaledDimensions(
  width: number,
  height: number,
  maxLongEdge = MAX_PASTE_IMAGE_LONG_EDGE
): { width: number; height: number } {
  if (width <= 0 || height <= 0) {
    return { width: 0, height: 0 };
  }
  const longEdge = Math.max(width, height);
  if (longEdge <= maxLongEdge) {
    return { width: Math.round(width), height: Math.round(height) };
  }
  const scale = maxLongEdge / longEdge;
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

async function decodeImageSizeAndDraw(
  blob: Blob
): Promise<{
  width: number;
  height: number;
  draw: (ctx: CanvasRenderingContext2D, w: number, h: number) => void;
  close?: () => void;
} | null> {
  if (typeof createImageBitmap === "function") {
    try {
      const bitmap = await createImageBitmap(blob);
      let closed = false;
      const closeBitmap = () => {
        if (!closed) {
          closed = true;
          bitmap.close();
        }
      };
      return {
        width: bitmap.width,
        height: bitmap.height,
        draw: (ctx, w, h) => {
          try {
            ctx.drawImage(bitmap, 0, 0, w, h);
          } finally {
            closeBitmap();
          }
        },
        close: closeBitmap,
      };
    } catch {
      // Fall through to HTMLImageElement decoding
    }
  }

  if (typeof Image === "undefined" || typeof URL === "undefined") {
    return null;
  }

  return new Promise((resolve) => {
    const objectUrl = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(objectUrl);
      resolve({
        width: img.naturalWidth || img.width,
        height: img.naturalHeight || img.height,
        draw: (ctx, w, h) => {
          ctx.drawImage(img, 0, 0, w, h);
        },
      });
    };
    img.onerror = () => {
      URL.revokeObjectURL(objectUrl);
      resolve(null);
    };
    img.src = objectUrl;
  });
}

function canvasToWebpBytes(
  canvas: HTMLCanvasElement,
  quality: number
): Promise<Uint8Array | null> {
  return new Promise((resolve) => {
    canvas.toBlob(
      async (blob) => {
        if (!blob || blob.type !== "image/webp") {
          resolve(null);
          return;
        }
        try {
          const buf = await blob.arrayBuffer();
          resolve(new Uint8Array(buf));
        } catch {
          resolve(null);
        }
      },
      "image/webp",
      quality
    );
  });
}

/**
 * Prepares a clipboard image for local storage and cloud sync:
 * - Preserves GIF (animation) and SVG (local-only, never synced to cloud).
 * - Scales raster screenshots so longest edge <= 2560px and encodes to WebP (q=0.82).
 * - Gracefully falls back to original bytes if WebP encoding is unavailable.
 */
export async function preparePastedImage(
  mimeType: string,
  bytes: Uint8Array
): Promise<PreparedPastedImage> {
  validateLocalImageFileSize(bytes.byteLength);
  const normalizedMime = mimeType.trim().toLowerCase();
  if (normalizedMime === "image/svg+xml") {
    throw new SvgImageUnsupportedError();
  }
  if (normalizedMime === "image/gif") {
    return {
      mimeType: normalizedMime,
      bytes,
      exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
      isLocalOnlyFormat: false,
    };
  }

  if (typeof document === "undefined" || typeof Blob === "undefined") {
    return {
      mimeType: normalizedMime || "image/png",
      bytes,
      exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
      isLocalOnlyFormat: false,
    };
  }

  let decoded: Awaited<ReturnType<typeof decodeImageSizeAndDraw>> = null;
  try {
    const blobPart: BlobPart =
      bytes.byteOffset === 0 &&
      bytes.byteLength === bytes.buffer.byteLength &&
      bytes.buffer instanceof ArrayBuffer
        ? bytes.buffer
        : (new Uint8Array(bytes).buffer as ArrayBuffer);
    const sourceBlob = new Blob([blobPart], {
      type: normalizedMime || "image/png",
    });
    decoded = await decodeImageSizeAndDraw(sourceBlob);
    if (!decoded || decoded.width <= 0 || decoded.height <= 0) {
      return {
        mimeType: normalizedMime || "image/png",
        bytes,
        exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
        isLocalOnlyFormat: false,
      };
    }

    const target = computeScaledDimensions(
      decoded.width,
      decoded.height,
      MAX_PASTE_IMAGE_LONG_EDGE
    );
    const canvas = document.createElement("canvas");
    canvas.width = target.width;
    canvas.height = target.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return {
        mimeType: normalizedMime || "image/png",
        bytes,
        exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
        isLocalOnlyFormat: false,
      };
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    decoded.draw(ctx, target.width, target.height);

    const webpBytes = await canvasToWebpBytes(canvas, PASTE_IMAGE_WEBP_QUALITY);
    if (webpBytes && webpBytes.byteLength > 0) {
      return {
        mimeType: "image/webp",
        bytes: webpBytes,
        exceedsCloudLimit: webpBytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
        isLocalOnlyFormat: false,
      };
    }
  } catch {
    // Fall back to original payload
  } finally {
    decoded?.close?.();
  }

  return {
    mimeType: normalizedMime || "image/png",
    bytes,
    exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
    isLocalOnlyFormat: false,
  };
}
