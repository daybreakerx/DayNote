export const MAX_PASTE_IMAGE_LONG_EDGE = 2560;
export const PASTE_IMAGE_WEBP_QUALITY = 0.82;
export const CLOUD_SYNC_MAX_ASSET_BYTES = 5 * 1024 * 1024;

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
): Promise<{ width: number; height: number; draw: (ctx: CanvasRenderingContext2D, w: number, h: number) => void } | null> {
  if (typeof createImageBitmap === "function") {
    try {
      const bitmap = await createImageBitmap(blob);
      return {
        width: bitmap.width,
        height: bitmap.height,
        draw: (ctx, w, h) => {
          try {
            ctx.drawImage(bitmap, 0, 0, w, h);
          } finally {
            bitmap.close();
          }
        },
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
  const normalizedMime = mimeType.trim().toLowerCase();
  const isSvg = normalizedMime === "image/svg+xml";
  if (isSvg || normalizedMime === "image/gif") {
    return {
      mimeType: normalizedMime,
      bytes,
      exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
      isLocalOnlyFormat: isSvg,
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

  try {
    const rawCopy = new Uint8Array(bytes.byteLength);
    rawCopy.set(bytes);
    const sourceBlob = new Blob([rawCopy.buffer], {
      type: normalizedMime || "image/png",
    });
    const decoded = await decodeImageSizeAndDraw(sourceBlob);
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
  }

  return {
    mimeType: normalizedMime || "image/png",
    bytes,
    exceedsCloudLimit: bytes.byteLength > CLOUD_SYNC_MAX_ASSET_BYTES,
    isLocalOnlyFormat: false,
  };
}
