/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;

// WebView2 on Windows is always a current Chromium. macOS and Linux bring their own WebKit: macOS 12,
// the oldest we support, has Safari 15, which cannot parse an ES2022 static block (one in a
// dependency left the window blank) and still needs -webkit- for user-select and mask.
const system = process.env.TAURI_ENV_PLATFORM ?? process.platform;

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**", "**/vendor/**"],
    },
  },
  build: {
    outDir: "build-web",
    target: system.startsWith("win") ? "es2022" : "safari15",
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("commonjsHelpers.js")) return "react";
          if (!id.includes("/node_modules/")) return;
          // @floating-ui/react-dom belongs with the controls. Matching only
          // its last path segment creates a cycle at React initialization.
          if (/\/node_modules\/(react|react-dom|scheduler)\//.test(id)) return "react";
          if (/\/node_modules\/(motion|framer-motion|motion-dom|motion-utils)\//.test(id)) return "motion";
          if (id.includes("/@radix-ui/") || id.includes("/@floating-ui/")) return "controls";
          if (id.includes("/lucide-react/")) return "icons";
        }
      }
    },
  },
  // Several tests import a component inside the test, and loading it counts against the limit: on
  // a busy machine that alone passes the default 5 s. None of them measures time.
  test: { testTimeout: 20_000 },
});
