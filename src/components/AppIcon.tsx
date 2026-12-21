export type AppIconSize = "sm" | "md" | "lg";

const SIZE_CLASS: Record<AppIconSize, string> = {
  sm: "h-6 w-6",
  md: "h-7 w-7",
  lg: "h-[52px] w-[52px]",
};

interface AppIconProps {
  size?: AppIconSize;
  className?: string;
}

export function AppIcon({ size = "md", className = "" }: AppIconProps) {
  const hasExplicitSize = /\b(h-|w-|size-)/.test(className);
  return (
    <img
      src="/favicon.svg"
      alt=""
      aria-hidden="true"
      draggable={false}
      className={`shrink-0 select-none drop-shadow-[0_1px_2px_rgba(80,62,20,0.22)] ${
        hasExplicitSize ? "" : SIZE_CLASS[size]
      } ${className}`.trim()}
    />
  );
}
