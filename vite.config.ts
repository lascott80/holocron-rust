import { resolve } from "node:path";
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const alias = {
  "@core": resolve(__dirname, "src/core"),
  "@shared": resolve(__dirname, "src/shared"),
  "@editor": resolve(__dirname, "src/editor"),
  // Deduplicate Mermaid's nested node_modules/katex against the top-level katex package.
  katex: resolve(__dirname, "node_modules/katex"),
};

// Strip legacy .woff/.ttf fallback font rules from KaTeX CSS: WebView2 always loads .woff2,
// saving ~780 KB and 40 unused font files in the packaged app.
const stripLegacyKatexFonts = {
  name: "strip-legacy-katex-fonts",
  enforce: "pre" as const,
  transform(code: string, id: string) {
    const clean = id.split("?")[0]!;
    if (!clean.endsWith("katex.min.css") && !clean.endsWith("katex.css")) return null;
    return code.replace(/,url\(fonts\/[^)]+\.(?:woff|ttf)\)\s*format\("[^"]+"\)/g, "");
  },
};

export default defineConfig({
  root: resolve(__dirname, "src/renderer"),
  resolve: { alias },
  plugins: [stripLegacyKatexFonts, svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "chrome120",
    outDir: resolve(__dirname, "dist"),
    emptyOutDir: true,
    rollupOptions: {
      input: {
        index: resolve(__dirname, "src/renderer/index.html"),
        capture: resolve(__dirname, "src/renderer/capture.html"),
      },
    },
  },
});
