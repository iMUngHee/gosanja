import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  plugins: [
    {
      name: "exclude-client-marker",
      generateBundle(_, output) {
        for (const chunk of Object.values(output)) {
          if (chunk.type !== "chunk") continue;
          for (const module of Object.keys(chunk.modules)) {
            if (
              /(?:^|[/\\])node_modules[/\\]client-only(?:[/\\]|$)/.test(module)
            )
              this.error(
                "client-only code entered the browser bundle: " + module,
              );
          }
        }
      },
    },
  ],
  worker: { format: "es" },
  build: { assetsInlineLimit: 0, target: "es2024" },
});
