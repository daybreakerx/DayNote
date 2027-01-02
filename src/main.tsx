import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { RootErrorBoundary } from "./components/ui/RootErrorBoundary";
import { recoveryBridge, telemetryBridge } from "./lib/bridge";
import { isWin10CssFrame } from "./lib/windowFrame";
// 共享编辑器样式必须先于 index.css 引入：
// index.css 的主题桥接依赖 `.dme-root` 的默认变量声明顺序。
import "@daybreakerx/markdown-editor/styles.css";
import "./index.css";

if (isWin10CssFrame()) {
  document.documentElement.style.backgroundColor = "transparent";
}

function formatUnknownError(reason: unknown): {
  message: string;
  stack: string | null;
} {
  if (reason instanceof Error) {
    return {
      message: reason.message || reason.name || "Error",
      stack: reason.stack ?? null,
    };
  }
  if (typeof reason === "string") {
    return { message: reason, stack: null };
  }
  try {
    return { message: JSON.stringify(reason), stack: null };
  } catch {
    return { message: String(reason), stack: null };
  }
}

if (typeof window !== "undefined") {
  window.addEventListener("error", (event) => {
    const err = event.error instanceof Error ? event.error : null;
    const location = event.filename
      ? `${event.filename}:${event.lineno}:${event.colno}`
      : "";
    const message =
      err?.message || event.message || "Unhandled window error";
    const stack = err?.stack || (location ? `at ${location}` : null);
    void recoveryBridge.reportFrontendError("window.onerror", message, stack);
    void telemetryBridge.recordFrontendError(
      "frontend_render_error",
      `window.onerror:${message.slice(0, 80)}`
    );
  });

  window.addEventListener("unhandledrejection", (event) => {
    const { message, stack } = formatUnknownError(event.reason);
    void recoveryBridge.reportFrontendError(
      "window.unhandledrejection",
      message,
      stack
    );
    void telemetryBridge.recordFrontendError(
      "frontend_unhandled_rejection",
      `window.unhandledrejection:${message.slice(0, 80)}`
    );
  });
}

createRoot(document.getElementById("root")!, {
  onUncaughtError(error, errorInfo) {
    console.error("[DayNote] Uncaught React error:", error, errorInfo.componentStack);
    const { message, stack } = formatUnknownError(error);
    const combinedStack = [stack, errorInfo.componentStack]
      .filter((s): s is string => Boolean(s?.trim()))
      .join("\n\nComponent Stack:\n");
    void recoveryBridge.reportFrontendError(
      "react.onUncaughtError",
      message,
      combinedStack || null
    );
    void telemetryBridge.recordFrontendError(
      "frontend_render_error",
      `react.onUncaughtError:${message.slice(0, 80)}`
    );
  },
  onCaughtError(error, errorInfo) {
    console.error("[DayNote] Caught React error:", error, errorInfo.componentStack);
  },
}).render(
  <StrictMode>
    <RootErrorBoundary>
      <App />
    </RootErrorBoundary>
  </StrictMode>
);
