import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  root: "src/mobile",
  plugins: [react()],
  // The drawn icons belong to a theme of the desktop window: the phone page keeps the plain ones.
  resolve: { alias: [{ find: /^\.\/icons$/, replacement: "lucide-react" }] },
  build: { outDir: "../../build-mobile", emptyOutDir: true, target: "es2020", cssTarget: "safari15", assetsInlineLimit: 0 },
});
