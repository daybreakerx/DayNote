import { describe, expect, it } from "vitest";
import {
  adaptResolvedImageSrc,
  dataUrlToBlobUrl,
  needsBlobConversion,
} from "./resolveImageSrc";

// 1x1 透明 PNG
const PNG_DATA_URL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
// 最小 BMP 头（内容不重要，只验证转换路径）
const BMP_DATA_URL = "data:image/bmp;base64,Qk0AAAAAAAAA";
const SVG_DATA_URL =
  "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=";

describe("needsBlobConversion", () => {
  it("returns false for raster data URLs already allowed by the shared package", () => {
    for (const mime of ["png", "jpeg", "jpg", "webp", "gif"]) {
      expect(needsBlobConversion(`data:image/${mime};base64,AAAA`)).toBe(false);
    }
  });

  it("returns true for bmp data URLs (read by daynote-core but not allow-listed)", () => {
    expect(needsBlobConversion(BMP_DATA_URL)).toBe(true);
  });

  it("returns false for SVG data URLs so allowSvgImages stays authoritative", () => {
    expect(needsBlobConversion(SVG_DATA_URL)).toBe(false);
    expect(needsBlobConversion("data:image/svg+xml,<svg/>")).toBe(false);
  });

  it("returns false for non-data URLs", () => {
    expect(needsBlobConversion("https://example.com/a.png")).toBe(false);
    expect(needsBlobConversion("asset://localhost/a.png")).toBe(false);
    expect(needsBlobConversion("blob:http://localhost/abc")).toBe(false);
    expect(needsBlobConversion("/assets/a.png")).toBe(false);
  });

  it("is case-insensitive", () => {
    expect(needsBlobConversion("DATA:IMAGE/BMP;base64,AAAA")).toBe(true);
    expect(needsBlobConversion("DATA:IMAGE/PNG;base64,AAAA")).toBe(false);
  });
});

describe("dataUrlToBlobUrl", () => {
  it("converts a base64 data URL into a blob URL", () => {
    const blobUrl = dataUrlToBlobUrl(BMP_DATA_URL);
    expect(blobUrl).toMatch(/^blob:/);
  });

  it("converts a percent-encoded (non-base64) data URL", () => {
    const blobUrl = dataUrlToBlobUrl("data:image/bmp,%41%42");
    expect(blobUrl).toMatch(/^blob:/);
  });

  it("returns a stable URL for repeated conversions of the same source", () => {
    expect(dataUrlToBlobUrl(BMP_DATA_URL)).toBe(dataUrlToBlobUrl(BMP_DATA_URL));
  });

  it("returns null for malformed input", () => {
    expect(dataUrlToBlobUrl("not-a-data-url")).toBeNull();
    expect(dataUrlToBlobUrl("data:image/bmp;base64,!!!not-base64!!!")).toBeNull();
  });
});

describe("adaptResolvedImageSrc", () => {
  it("passes through null", () => {
    expect(adaptResolvedImageSrc(null)).toBeNull();
  });

  it("passes through allow-listed raster data URLs unchanged", () => {
    expect(adaptResolvedImageSrc(PNG_DATA_URL)).toBe(PNG_DATA_URL);
  });

  it("passes through SVG data URLs unchanged (never bypasses allowSvgImages)", () => {
    expect(adaptResolvedImageSrc(SVG_DATA_URL)).toBe(SVG_DATA_URL);
  });

  it("passes through remote and local URLs unchanged", () => {
    expect(adaptResolvedImageSrc("https://example.com/a.bmp")).toBe(
      "https://example.com/a.bmp"
    );
    expect(adaptResolvedImageSrc("asset://localhost/a.bmp")).toBe(
      "asset://localhost/a.bmp"
    );
  });

  it("converts bmp data URLs to blob URLs", () => {
    expect(adaptResolvedImageSrc(BMP_DATA_URL)).toMatch(/^blob:/);
  });

  it("falls back to the original URL when conversion fails", () => {
    const broken = "data:image/bmp;base64,!!!not-base64!!!";
    expect(adaptResolvedImageSrc(broken)).toBe(broken);
  });
});
