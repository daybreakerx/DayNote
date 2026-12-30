import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          const normalized = id.replace(/\\/g, "/");
          if (
            normalized.includes("node_modules/react/") ||
            normalized.includes("node_modules/react-dom/") ||
            normalized.includes("node_modules/scheduler/")
          ) {
            return "vendor-react";
          }
          // 仅合并首屏必用的核心 Lezer / CodeMirror 包，避免把 @codemirror/language-data
          // 动态按需加载的各语言语法解析器（@codemirror/lang-* / @lezer/*）全部打入首屏包。
          if (
            normalized.includes("node_modules/@lezer/common/") ||
            normalized.includes("node_modules/@lezer/lr/") ||
            normalized.includes("node_modules/@lezer/highlight/") ||
            normalized.includes("node_modules/@lezer/markdown/")
          ) {
            return "vendor-lezer";
          }
          if (
            normalized.includes("node_modules/@codemirror/state/") ||
            normalized.includes("node_modules/@codemirror/view/") ||
            normalized.includes("node_modules/@codemirror/language/") ||
            normalized.includes("node_modules/@codemirror/commands/") ||
            normalized.includes("node_modules/@codemirror/lang-markdown/") ||
            normalized.includes("node_modules/@codemirror/language-data/")
          ) {
            return "vendor-codemirror";
          }
          if (normalized.includes("node_modules/lucide-react/")) {
            return "vendor-icons";
          }
        },
      },
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: [
        "**/.daynote-dev/**",
        "**/dist/**",
        "**/target/**",
        "**/src-tauri/**",
        "**/crates/**",
        "**/e2e/**",
      ],
    },
  },
});
