import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { RootErrorBoundary } from "./components/RootErrorBoundary";
import { isWin10CssFrame } from "./lib/windowFrame";
// 共享编辑器样式必须先于 index.css 引入：
// index.css 的主题桥接依赖 `.dme-root` 的默认变量声明顺序。
import "@daybreakerx/markdown-editor/styles.css";
import "./index.css";

if (isWin10CssFrame()) {
  document.documentElement.style.backgroundColor = "transparent";
}

createRoot(document.getElementById("root")!, {
  onUncaughtError(error, errorInfo) {
    console.error("[DayNote] Uncaught React error:", error, errorInfo.componentStack);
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
