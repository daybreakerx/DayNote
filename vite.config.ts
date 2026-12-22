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
          if (id.includes("node_modules/react") || id.includes("node_modules/react-dom")) {
            return "vendor-react";
          }
          // CodeMirror / Lezer 拆成两块：合并成一个 chunk 会超过 Vite 默认的
          // 500 KB 提示线（实测约 507 KB）。按 @lezer 与 @codemirror 分开即可各自落在阈值内。
          if (id.includes("node_modules/@lezer")) {
            return "vendor-lezer";
          }
          if (
            id.includes("node_modules/@codemirror") ||
            id.includes("node_modules/codemirror")
          ) {
            return "vendor-codemirror";
          }
          if (id.includes("node_modules/lucide-react")) {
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
      ],
    },
  },
});
