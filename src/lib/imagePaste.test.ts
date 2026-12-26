import { describe, expect, it } from "vitest";
import {
  CLOUD_SYNC_MAX_ASSET_BYTES,
  ImageTooLargeError,
  MAX_LOCAL_IMAGE_BYTES,
  computeScaledDimensions,
  preparePastedImage,
  runWithImagePasteLimit,
  validateLocalImageFileSize,
} from "./imagePaste";

describe("imagePaste", () => {
  it("keeps dimensions unchanged when longest edge is within 2560px", () => {
    expect(computeScaledDimensions(1920, 1080)).toEqual({
      width: 1920,
      height: 1080,
    });
    expect(computeScaledDimensions(2560, 1440)).toEqual({
      width: 2560,
      height: 1440,
    });
  });

  it("scales proportionally when longest edge exceeds 2560px", () => {
    expect(computeScaledDimensions(5120, 2880)).toEqual({
      width: 2560,
      height: 1440,
    });
    expect(computeScaledDimensions(1000, 4000)).toEqual({
      width: 640,
      height: 2560,
    });
  });

  it("marks SVG as local-only and detects >5MB assets", async () => {
    const svg = await preparePastedImage(
      "image/svg+xml",
      new TextEncoder().encode("<svg></svg>")
    );
    expect(svg.isLocalOnlyFormat).toBe(true);
    expect(svg.mimeType).toBe("image/svg+xml");
    expect(svg.exceedsCloudLimit).toBe(false);

    const oversized = new Uint8Array(CLOUD_SYNC_MAX_ASSET_BYTES + 1);
    const gif = await preparePastedImage("image/gif", oversized);
    expect(gif.exceedsCloudLimit).toBe(true);
    expect(gif.mimeType).toBe("image/gif");
  });

  it("validates local 20MB image size limit before decoding", async () => {
    expect(() => validateLocalImageFileSize(MAX_LOCAL_IMAGE_BYTES)).not.toThrow();
    expect(() => validateLocalImageFileSize(MAX_LOCAL_IMAGE_BYTES + 1)).toThrow(
      ImageTooLargeError
    );
    await expect(
      preparePastedImage("image/png", new Uint8Array(MAX_LOCAL_IMAGE_BYTES + 1))
    ).rejects.toThrow(ImageTooLargeError);
  });

  it("caps concurrent image paste tasks to max concurrency", async () => {
    let active = 0;
    let peak = 0;
    const tasks = Array.from({ length: 6 }, (_, i) =>
      runWithImagePasteLimit(async () => {
        active += 1;
        peak = Math.max(peak, active);
        await new Promise((r) => setTimeout(r, 10));
        active -= 1;
        return i;
      }, 2)
    );
    const results = await Promise.all(tasks);
    expect(results).toEqual([0, 1, 2, 3, 4, 5]);
    expect(peak).toBeLessThanOrEqual(2);
  });
});
