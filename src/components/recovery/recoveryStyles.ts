import { formatMegabytes, getErrorMessage } from "../../lib/formatters";
import {
  PRIMARY_BUTTON_LG_CLASS,
  SCROLLABLE_CLASS,
  UTILITY_SECONDARY_BUTTON_CLASS,
  WARM_THEME,
} from "../../lib/uiTheme";

export const RECOVERY_THEME = {
  ...WARM_THEME,
  header: WARM_THEME.sidebar,
  surface: "rgba(255, 255, 255, 0.48)",
} as const;

export const AUTO_UPDATE_COUNTDOWN_SECS = 5;

export const PRIMARY_BUTTON_CLASS = PRIMARY_BUTTON_LG_CLASS;
export const SECONDARY_BUTTON_CLASS = UTILITY_SECONDARY_BUTTON_CLASS;

export { formatMegabytes, getErrorMessage, SCROLLABLE_CLASS };

export interface ActionFeedback {
  tone: "success" | "error";
  text: string;
}
