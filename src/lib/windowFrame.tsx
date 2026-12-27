import { useEffect, useRef, type ReactNode } from "react";
import { isTauriRuntime, windowBridge } from "./bridge";

export const WIN10_FRAME_CARD_CLASSES =
  "rounded-[10px] border shadow-[0_6px_18px_-2px_rgba(35,32,26,0.22),0_2px_6px_-1px_rgba(35,32,26,0.12)]";

export function isWin10CssFrame(): boolean {
  return (
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("frame") === "win10"
  );
}

export function useWin10TransparentDocument(win10Frame: boolean): void {
  useEffect(() => {
    if (win10Frame && typeof document !== "undefined") {
      document.documentElement.style.backgroundColor = "transparent";
    }
  }, [win10Frame]);
}

export function useRevealUtilityWindow(ready: boolean): void {
  const revealedRef = useRef(false);

  useEffect(() => {
    if (!ready || revealedRef.current || !isTauriRuntime()) {
      return;
    }

    let raf1: number | null = null;
    let raf2: number | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;

    const cleanup = () => {
      if (raf1 !== null && typeof window.cancelAnimationFrame === "function") {
        window.cancelAnimationFrame(raf1);
        raf1 = null;
      }
      if (raf2 !== null && typeof window.cancelAnimationFrame === "function") {
        window.cancelAnimationFrame(raf2);
        raf2 = null;
      }
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
    };

    const reveal = () => {
      if (revealedRef.current) return;
      revealedRef.current = true;
      cleanup();
      void windowBridge.revealUtilityWindow();
    };

    timer = setTimeout(reveal, 60);

    if (typeof window.requestAnimationFrame === "function") {
      raf1 = window.requestAnimationFrame(() => {
        raf1 = null;
        raf2 = window.requestAnimationFrame(() => {
          raf2 = null;
          reveal();
        });
      });
    }

    return cleanup;
  }, [ready]);
}

export function Win10FrameWrapper({
  win10Frame,
  children,
}: {
  win10Frame: boolean;
  children: ReactNode;
}) {
  return (
    <div className={win10Frame ? "h-screen w-screen p-2" : "h-screen w-screen"}>
      {children}
    </div>
  );
}
