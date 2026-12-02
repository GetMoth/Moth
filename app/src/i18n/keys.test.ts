import { describe, expect, it } from "vitest";

type Fs = {
  readFileSync: (path: string, encoding: string) => string;
  writeFileSync: (path: string, data: string) => void;
  readdirSync: (path: string, opts: { recursive: true }) => string[];
};
// @ts-expect-error the project has no node types; vitest runs in node
const fs = (await import("node:fs")) as Fs;
const dir = (import.meta as unknown as { dirname: string }).dirname;
const src = `${dir}/..`;
const keysFile = `${dir}/../../../moth-core/src/i18n/ui_keys.json`;
const env = (globalThis as unknown as { process: { env: Record<string, string | undefined> } }).process.env;

const CALL = /\bt\(\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|`([^`$\\]*)`)/g;
const PLURAL = /\btp\([^,()]+(?:\([^()]*\))?[^,()]*,\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"/g;

function sources(): [string, string][] {
  return fs
    .readdirSync(src, { recursive: true })
    .filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f) && !/^(gallery|mock)\//.test(f))
    .map((f) => [f, fs.readFileSync(`${src}/${f}`, "utf8")]);
}

function scan(): string[] {
  const keys = new Set<string>();
  for (const [, text] of sources()) {
    for (const m of text.matchAll(CALL)) {
      const raw = m[1] ?? m[2] ?? m[3] ?? "";
      keys.add(m[3] !== undefined ? raw : (JSON.parse(`"${raw.replace(/\\'/g, "'")}"`) as string));
    }
    for (const m of text.matchAll(PLURAL)) {
      keys.add(JSON.parse(`"${m[1] ?? ""}"`) as string);
      keys.add(JSON.parse(`"${m[2] ?? ""}"`) as string);
    }
  }
  return [...keys].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

describe("UI keys", () => {
  it("moth-core's ui_keys.json lists every t() key (UPDATE_UI_KEYS=1 npx vitest run src/i18n rewrites it)", () => {
    const found = scan();
    if (env.UPDATE_UI_KEYS) fs.writeFileSync(keysFile, `${JSON.stringify(found, null, 1)}\n`);
    expect(JSON.parse(fs.readFileSync(keysFile, "utf8"))).toEqual(found);
  });

  it("every t() and tp() call names its English text as a literal, so the scan sees it", () => {
    const loose = sources().flatMap(([f, text]) =>
      [...text.matchAll(/\bt\(\s*([^"'`\s)])|\btp\([^,]+,\s*([^"\s])/g)].filter(() => !f.startsWith("i18n/")).map((m) => `${f}: ${m[0]}`),
    );
    expect(loose).toEqual([]);
  });

  it("every translation in catalogues/ui is for a key the app still uses", () => {
    const keys = new Set(scan());
    const dirUi = `${dir}/../../../moth-core/src/i18n/catalogues/ui`;
    const stale = fs
      .readdirSync(dirUi, { recursive: true })
      .filter((f) => f.endsWith(".json"))
      .flatMap((f) => Object.keys(JSON.parse(fs.readFileSync(`${dirUi}/${f}`, "utf8")) as Record<string, string>).filter((k) => !keys.has(k.split("|")[0] ?? k)).map((k) => `${f}: ${k}`));
    expect(stale).toEqual([]);
  });

  it("every catalogue in catalogues/ui translates every key", () => {
    const dirUi = `${dir}/../../../moth-core/src/i18n/catalogues/ui`;
    const missing = fs
      .readdirSync(dirUi, { recursive: true })
      .filter((f) => f.endsWith(".json"))
      .flatMap((f) => {
        const have = Object.keys(JSON.parse(fs.readFileSync(`${dirUi}/${f}`, "utf8")) as Record<string, string>).map((k) => k.split("|")[0] ?? k);
        const set = new Set(have);
        return scan()
          .filter((k) => !set.has(k))
          .map((k) => `${f}: ${k}`);
      });
    expect(missing).toEqual([]);
  });
});
