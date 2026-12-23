import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  root: "src/mobile",
  plugins: [react()],
  build: { outDir: "../../build-mobile", emptyOutDir: true, target: "es2020", cssTarget: "safari15", assetsInlineLimit: 0 },
});
