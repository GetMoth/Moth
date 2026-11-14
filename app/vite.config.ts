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

// Port and host must match src-tauri/tauri.dev.conf.json's devUrl.
export default defineConfig({
  plugins: [phosphorWoff2Only(), react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
      },
  build: {
    target: "es2022",
    outDir: "dist",
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: "fonts-world", test: /@fontsource-variable\/noto-sans|src\/styles\/fontsWorld/, priority: 30 },
            { name: "vendor", test: /node_modules/, priority: 20 },
            { name: "core", test: /src\/(components|shell|fx|brand)\/|src\/api\/(?!fixture)/, priority: 10 },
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
