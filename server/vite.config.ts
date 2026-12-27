import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// One page, script and stylesheet with fixed names: the server compiles them in by name, and
// CI compares a fresh build with the committed one.
export default defineConfig({
  root: "src-js",
  plugins: [react()],
  build: {
    outDir: "../web",
    emptyOutDir: true,
    // would add an inline script, which the server's content security policy refuses
    modulePreload: false,
    rollupOptions: { output: { entryFileNames: "app.js", assetFileNames: "app[extname]" } },
  },
  // `npm run dev` beside a running server, which keeps answering the API
  server: { proxy: { "/api": { target: "http://127.0.0.1:8741", changeOrigin: true } } },
  test: { environment: "jsdom" },
});
