import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";
import type { Plugin } from "vite";
import react from "@vitejs/plugin-react";

const phosphorWoff2Only = (): Plugin => ({
  name: "phosphor-woff2-only",
  enforce: "pre",
  transform(code, id) {
    if (!/@phosphor-icons\/web\/src\/(regular|fill)\/style\.css/.test(id)) return null;
    return code.replace(/(url\("[^"]+\.woff2"\) format\("woff2"\))[^;]*;/, "$1;");
  },
});

const fontsourceWoff2Only = (): Plugin => ({
  name: "fontsource-woff2-only",
  enforce: "pre",
  transform(code, id) {
    if (!/@fontsource\/[^/]+\/\d+\.css/.test(id)) return null;
    return code.replace(/,\s*url\([^)]+\.woff\) format\('woff'\)/g, "");
  },
});

/** A release build fails if any paid theme source (a sibling moth-themes checkout) made it into the bundle. */
const noPaidThemes = (): Plugin => ({
  name: "no-paid-themes",
  apply: (_, env) => env.command === "build" && process.env.VITE_BENCH !== "1",
  generateBundle(_, bundle) {
    const leaked = [...this.getModuleIds()].filter((id) => /moth-themes|\/themes\/themes\//.test(id));
    const marked = Object.values(bundle).filter((c) => c.type === "chunk" && c.code.includes("moth.effect(")).map((c) => c.fileName);
    if (leaked.length || marked.length) this.error(`paid theme code in a release build: ${[...leaked, ...marked].join(", ")}`);
  },
});

const fxFrameDevOrigin = (): Plugin => ({
  name: "fx-frame-dev-origin",
  apply: "serve",
  configureServer(server) {
    server.middlewares.use((req, res, next) => {
      if (req.url?.split("?")[0] !== "/fx-frame.html") return next();
      const html = readFileSync(new URL("./public/fx-frame.html", import.meta.url), "utf8").replace(/script-src ([^;]+);/, "script-src $1 http://127.0.0.1:1420;");
      res.setHeader("Content-Type", "text/html; charset=utf-8");
      res.end(html);
    });
  },
});

// Port and host must match src-tauri/tauri.dev.conf.json's devUrl.
export default defineConfig({
  plugins: [phosphorWoff2Only(), fontsourceWoff2Only(), react(), noPaidThemes(), fxFrameDevOrigin()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    fs: { allow: [".", "../../moth-themes"] },
  },
  build: {
    target: "es2022",
    outDir: "dist",
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: "fonts-world", test: /@fontsource-variable\/noto-sans|src\/styles\/fontsWorld/, priority: 30 },
            // qrcode-generator is only used by the pairing screens (first run, Settings), which load lazily: left out of the
            // startup vendor chunk, it travels with them.
            { name: "vendor", test: /node_modules\/(?!qrcode-generator\/)/, priority: 20 },
            { name: "core", test: /src\/(components|shell|fx|brand)\/(?!CommandPalette|WhatsNewDialog|useWindowed|useProgressive)|src\/api\/(?!fixture|unavailable)/, priority: 10 },
          ],
        },
      },
    },
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test-setup.ts"],
    restoreMocks: true,
    testTimeout: 20000,
  },
});
