import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// `--mode fixture` builds a copy with a made-up core, for tests and
// screenshots. The shipped bundle never contains it.
export default defineConfig({
  root: import.meta.dirname,
  base: "./",
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: { outDir: "dist", emptyOutDir: true, target: "es2022", assetsInlineLimit: 0 },
});
