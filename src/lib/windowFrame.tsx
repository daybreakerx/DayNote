import { useEffect, type ReactNode } from "react";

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

export function Win10FrameWrapper({
  win10Frame,
  children,
}: {
  win10Frame: boolean;
  children: ReactNode;
}) {
  if (!win10Frame) {
    return children;
  }
  return <div className="h-screen w-screen p-2">{children}</div>;
}
