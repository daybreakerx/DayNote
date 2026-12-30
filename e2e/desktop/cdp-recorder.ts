import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import type { CDPSession, Page } from "@playwright/test";

export interface CdpRecorderOptions {
  outputMp4Path: string;
  fps?: number;
  quality?: number;
  maxWidth?: number;
  maxHeight?: number;
}

export interface CdpRecorderHandle {
  stop: () => Promise<{ mode: "mp4" | "frames"; outputPath: string; frames: number }>;
}

function isFfmpegAvailable(): boolean {
  const probe = spawnSync("ffmpeg", ["-version"], { stdio: "ignore" });
  return probe.status === 0;
}

/**
 * Headless-reliable video recorder for WebView2 / Chromium over CDP.
 * Streams `Page.startScreencast` JPEG frames directly into `ffmpeg` stdin (`image2pipe`)
 * so headless Windows CI never produces black frames. Falls back to saving raw JPEG frames
 * when `ffmpeg` is not installed.
 */
export async function startCdpScreencastRecorder(
  page: Page,
  options: CdpRecorderOptions
): Promise<CdpRecorderHandle> {
  const fps = options.fps ?? 15;
  const quality = options.quality ?? 80;
  const outMp4 = path.resolve(options.outputMp4Path);
  fs.mkdirSync(path.dirname(outMp4), { recursive: true });

  const useFfmpeg = isFfmpegAvailable();
  const fallbackFramesDir = outMp4.replace(/\.mp4$/i, "-frames");
  let ffmpegProc: ChildProcess | null = null;
  let ffmpegDone: Promise<void> = Promise.resolve();

  if (useFfmpeg) {
    ffmpegProc = spawn(
      "ffmpeg",
      [
        "-y",
        "-f",
        "image2pipe",
        "-vcodec",
        "mjpeg",
        "-r",
        String(fps),
        "-i",
        "-",
        "-vf",
        "pad=ceil(iw/2)*2:ceil(ih/2)*2",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        "28",
        "-preset",
        "veryfast",
        "-movflags",
        "+faststart",
        outMp4,
      ],
      { stdio: ["pipe", "ignore", "pipe"] }
    );
    ffmpegDone = new Promise<void>((resolve) => {
      ffmpegProc?.once("close", () => resolve());
      ffmpegProc?.once("error", () => resolve());
    });
  } else {
    fs.mkdirSync(fallbackFramesDir, { recursive: true });
  }

  const cdp: CDPSession = await page.context().newCDPSession(page);
  let frameCount = 0;
  let stopped = false;

  const onFrame = async (event: { data: string; sessionId: number }) => {
    try {
      await cdp.send("Page.screencastFrameAck", { sessionId: event.sessionId });
    } catch {
      // Ignore ack errors if session closed during teardown.
    }
    if (stopped) return;
    frameCount += 1;
    const buf = Buffer.from(event.data, "base64");
    if (ffmpegProc?.stdin && ffmpegProc.stdin.writable) {
      ffmpegProc.stdin.write(buf);
    } else if (!useFfmpeg) {
      const file = path.join(fallbackFramesDir, `frame-${String(frameCount).padStart(5, "0")}.jpg`);
      fs.writeFileSync(file, buf);
    }
  };

  cdp.on("Page.screencastFrame", onFrame);
  await cdp.send("Page.startScreencast", {
    format: "jpeg",
    quality,
    maxWidth: options.maxWidth ?? 1280,
    maxHeight: options.maxHeight ?? 800,
    everyNthFrame: 1,
  });

  return {
    async stop() {
      if (stopped) {
        return {
          mode: useFfmpeg ? "mp4" : "frames",
          outputPath: useFfmpeg ? outMp4 : fallbackFramesDir,
          frames: frameCount,
        };
      }
      stopped = true;
      cdp.off("Page.screencastFrame", onFrame);
      try {
        await cdp.send("Page.stopScreencast");
      } catch {
        // Session may already be closed.
      }
      try {
        await cdp.detach();
      } catch {
        // Ignore detach errors.
      }
      if (ffmpegProc) {
        if (ffmpegProc.stdin && ffmpegProc.stdin.writable) {
          ffmpegProc.stdin.end();
        }
        await ffmpegDone;
      }
      return {
        mode: useFfmpeg ? "mp4" : "frames",
        outputPath: useFfmpeg ? outMp4 : fallbackFramesDir,
        frames: frameCount,
      };
    },
  };
}
