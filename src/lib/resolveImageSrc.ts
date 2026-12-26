/**
 * 桌面端图片解析适配层。
 *
 * 背景：`@daybreakerx/markdown-editor` 对 `resolveImageSrc` 的返回值做安全白名单校验
 * （`isAllowedResolvedImageSrc`），仅放行 `https?://`、`blob:`、`asset://`、`file://`、
 * 绝对路径与 `data:image/(png|jpeg|jpg|webp|gif);`。
 *
 * 而桌面端 `read_note_image` 会把本地图片读成 `data:{mime};base64,...`，
 * 其中 `crates/daynote-core` 的 `mime_for_image_extension` 还支持 `bmp`。
 * 若不做转换，本地 `.bmp` 图片会在共享编辑器里被判为「无法加载图片」。
 *
 * 这里只把「共享包未放行、但属于光栅图」的 data URL 转成 `blob:` URL（共享包放行 `blob:`）。
 * SVG data URL 一律不转换 —— 是否渲染交由共享包的 `allowSvgImages` 决定，
 * 避免绕过安全开关。
 */

/** 共享包 `isAllowedResolvedImageSrc` 放行的 data URL 前缀。 */
const SHARED_ALLOWED_DATA_IMAGE_RE =
  /^data:image\/(?:png|jpeg|jpg|webp|gif);/i;

/** SVG data URL：始终交由共享包 `allowSvgImages` 裁决，绝不转成 blob。 */
const SVG_DATA_IMAGE_RE = /^data:image\/svg\+xml[;,]/i;

const DATA_URL_RE = /^data:([^;,]+)(;base64)?,(.*)$/is;

export const MAX_BLOB_URL_CACHE_ENTRIES = 64;

const blobUrlCache = new Map<string, string>();
const deferredRevokeUrls = new Set<string>();

function collectActiveDomBlobUrls(): Set<string> | null {
  if (typeof document === "undefined" || typeof document.querySelectorAll !== "function") {
    return null;
  }
  const active = new Set<string>();
  const imgs = document.querySelectorAll('img[src^="blob:"]');
  for (const img of imgs) {
    const attrSrc = img.getAttribute("src");
    if (attrSrc) active.add(attrSrc);
    const propSrc = (img as HTMLImageElement).src;
    if (propSrc) active.add(propSrc);
  }
  return active;
}

function safeRevokeObjectUrl(blobUrl: string): void {
  try {
    URL.revokeObjectURL(blobUrl);
  } catch {
    // Ignore revoke errors in non-browser test environments
  }
}

function sweepDeferredRevokes(activeDomUrls: Set<string> | null): void {
  if (deferredRevokeUrls.size === 0) return;
  for (const url of Array.from(deferredRevokeUrls)) {
    if (!activeDomUrls || !activeDomUrls.has(url)) {
      deferredRevokeUrls.delete(url);
      safeRevokeObjectUrl(url);
    }
  }
}

function setBlobUrlCache(key: string, blobUrl: string): void {
  const activeDomUrls = collectActiveDomBlobUrls();
  sweepDeferredRevokes(activeDomUrls);

  const existing = blobUrlCache.get(key);
  if (existing && existing !== blobUrl) {
    if (activeDomUrls?.has(existing)) {
      deferredRevokeUrls.add(existing);
    } else {
      safeRevokeObjectUrl(existing);
    }
    blobUrlCache.delete(key);
  }
  blobUrlCache.set(key, blobUrl);

  if (blobUrlCache.size <= MAX_BLOB_URL_CACHE_ENTRIES) return;
  for (const [candidateKey, candidateUrl] of Array.from(blobUrlCache.entries())) {
    if (blobUrlCache.size <= MAX_BLOB_URL_CACHE_ENTRIES) break;
    if (candidateKey === key) continue;
    blobUrlCache.delete(candidateKey);
    if (activeDomUrls?.has(candidateUrl)) {
      deferredRevokeUrls.add(candidateUrl);
    } else {
      safeRevokeObjectUrl(candidateUrl);
    }
  }
}

export function clearBlobUrlCache(): void {
  for (const blobUrl of blobUrlCache.values()) {
    safeRevokeObjectUrl(blobUrl);
  }
  blobUrlCache.clear();
  for (const blobUrl of deferredRevokeUrls) {
    safeRevokeObjectUrl(blobUrl);
  }
  deferredRevokeUrls.clear();
}

export function getBlobUrlCacheSize(): number {
  return blobUrlCache.size;
}

/**
 * 判断一个已解析的图片 URL 是否需要转换为 `blob:` 才能通过共享包白名单。
 * 仅对「data URL 且属于未被共享包放行的光栅图」返回 true。
 */
export function needsBlobConversion(url: string): boolean {
  const trimmed = url.trim();
  if (!/^data:image\//i.test(trimmed)) return false;
  if (SVG_DATA_IMAGE_RE.test(trimmed)) return false;
  return !SHARED_ALLOWED_DATA_IMAGE_RE.test(trimmed);
}

function decodeBase64ToBytes(base64: string): Uint8Array | null {
  try {
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return bytes;
  } catch {
    return null;
  }
}

/**
 * 把 data URL 转换为 `blob:` URL。转换失败时返回 null（由上层回退为原 URL，
 * 最终由共享包判定为加载失败并展示错误占位）。
 */
export function dataUrlToBlobUrl(url: string): string | null {
  const trimmed = url.trim();
  const cached = blobUrlCache.get(trimmed);
  if (cached) {
    // Promote to most-recently-used in LRU order
    blobUrlCache.delete(trimmed);
    blobUrlCache.set(trimmed, cached);
    return cached;
  }

  const match = DATA_URL_RE.exec(trimmed);
  if (!match) return null;
  const mime = match[1];
  const isBase64 = Boolean(match[2]);
  const payload = match[3];

  let bytes: Uint8Array | null;
  if (isBase64) {
    bytes = decodeBase64ToBytes(payload);
  } else {
    try {
      bytes = new TextEncoder().encode(decodeURIComponent(payload));
    } catch {
      bytes = null;
    }
  }
  if (!bytes) return null;

  try {
    const blob = new Blob([bytes as unknown as BlobPart], { type: mime });
    const blobUrl = URL.createObjectURL(blob);
    setBlobUrlCache(trimmed, blobUrl);
    return blobUrl;
  } catch {
    return null;
  }
}

/**
 * 把桌面端解析出的图片 URL 规整为共享包白名单可接受的形式。
 *
 * 非 data URL、SVG 以及共享包已放行的光栅 data URL 原样返回；
 * 共享包未放行的光栅 data URL（如 `data:image/bmp`）转为 `blob:`。
 * 转换失败时返回原 URL，最终由共享包判定为加载失败并展示错误占位。
 */
export function adaptResolvedImageSrc(url: string | null): string | null {
  if (!url) return null;
  if (!needsBlobConversion(url)) return url;
  return dataUrlToBlobUrl(url) ?? url;
}
