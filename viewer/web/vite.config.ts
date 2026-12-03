import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  worker: { format: "es" },
  build: { assetsInlineLimit: 0, target: "es2024" },
});
