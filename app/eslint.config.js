import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import reactRefresh from "eslint-plugin-react-refresh";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "src/bindings"] },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: { ecmaVersion: 2022, globals: globals.browser },
    plugins: { "react-hooks": reactHooks, "react-refresh": reactRefresh },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "react-refresh/only-export-components": ["warn", { allowConstantExport: true }],
      "no-restricted-imports": [
        "error",
        {
          paths: [{ name: "@tauri-apps/api/core", message: "Go through src/api (MothApi) instead." }],
          patterns: [{ group: ["@tauri-apps/*"], message: "Go through src/api (MothApi) instead." }],
        },
      ],
    },
  },
  {
    files: ["src/gallery/**"],
    rules: { "react-refresh/only-export-components": "off" },
  },
  {
    files: ["src/api/tauri.ts"],
    rules: { "no-restricted-imports": "off" },
  },
);
