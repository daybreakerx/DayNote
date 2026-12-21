import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { isWin10CssFrame } from "./lib/windowFrame";
import "./index.css";

if (isWin10CssFrame()) {
  document.documentElement.style.backgroundColor = "transparent";
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>
);
