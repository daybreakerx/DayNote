export const WARM_THEME = {
  background: "#FCF6CE",
  sidebar: "#F5EDC0",
  border: "#E7DDB0",
  borderStrong: "#DCCF9C",
  text: "#23201A",
  muted: "#7A725A",
  faint: "#A79E80",
  accent: "#E8844E",
} as const;

export const PRIMARY_BUTTON_BASE_CLASS =
  "inline-flex items-center justify-center gap-1.5 rounded-lg bg-[#E8844E] text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F] active:bg-[#D06D38] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/45 disabled:cursor-not-allowed disabled:opacity-60";

export const PRIMARY_BUTTON_CLASS = `${PRIMARY_BUTTON_BASE_CLASS} h-7 px-3`;

export const PRIMARY_BUTTON_LG_CLASS = `${PRIMARY_BUTTON_BASE_CLASS} h-8 px-3`;

export const SECONDARY_BUTTON_CLASS =
  "inline-flex h-7 items-center justify-center gap-1.5 rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-2.5 text-xs font-medium text-[#23201A] shadow-[inset_0_1px_0_rgba(255,255,255,0.8),0_1px_2px_rgba(80,62,20,0.06)] transition hover:bg-[#FFF6D6] active:bg-[#F3E8BC] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-50";

export const UTILITY_SECONDARY_BUTTON_CLASS =
  "inline-flex h-8 items-center justify-center gap-1.5 rounded-lg border border-[#E7DDB0] bg-[#F5EDC0] px-3 text-xs font-medium text-[#23201A] transition hover:bg-[#EFE5B5] active:bg-[#E8DDA9] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed disabled:opacity-60";

export const GHOST_BUTTON_BASE_CLASS =
  "inline-flex items-center justify-center rounded-lg text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#E8844E]/35 disabled:cursor-not-allowed";

export const GHOST_BUTTON_CLASS = `${GHOST_BUTTON_BASE_CLASS} h-7 gap-1.5 px-2.5 disabled:opacity-45`;

export const GROUP_TITLE_CLASS =
  "mb-1.5 mt-4 px-0.5 text-[11px] font-semibold tracking-[0.05em] text-[#A79E80] first:mt-0.5";

export const SECTION_CARD_CLASS = "overflow-hidden rounded-xl border";

export const SECTION_CARD_STYLE = {
  backgroundColor: "rgba(255, 255, 255, 0.44)",
  borderColor: WARM_THEME.border,
} as const;

const SCROLLABLE_BASE_CLASS =
  "overflow-y-auto [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-[#D8CBA0] [&::-webkit-scrollbar-track]:bg-transparent";

export const SCROLLABLE_CLASS = `${SCROLLABLE_BASE_CLASS} [&::-webkit-scrollbar]:w-1.5`;
export const SCROLLABLE_MEDIUM_CLASS = `${SCROLLABLE_BASE_CLASS} [&::-webkit-scrollbar]:w-[5px]`;
export const SCROLLABLE_THIN_CLASS = `${SCROLLABLE_BASE_CLASS} [&::-webkit-scrollbar]:w-1`;
