import { describe, expect, it } from "vitest";
import {
  CLOUD_SYNC_MAX_ASSET_BYTES,
  computeScaledDimensions,
  preparePastedImage,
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
});
