let copy: Readonly<Record<string, string>> = {};
let rules = new Intl.PluralRules("en");
let pseudo = false;
let lang = "en";

export function setUiCopy(next: Record<string, string>, code = "en"): void {
  copy = next;
  rules = new Intl.PluralRules(code);
  lang = code;
}

/** The chosen language's code, "en" when none was set. */
export const uiLang = (): string => lang;

/** A number in the chosen language's grouping and decimal marks ("1,234.5", "1 234,5"). */
export function num(n: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(lang === "en" ? "en-GB" : lang, options).format(n);
}

/** A date in the chosen language's own words and order. English keeps Moth's own short forms, so this is for other languages. */
export function dateIn(date: Date, options: Intl.DateTimeFormatOptions): string {
  return new Intl.DateTimeFormat(lang, options).format(date);
}

export function setPseudoLocale(on: boolean): void {
  pseudo = on;
}

export function t(english: string, ...args: (string | number)[]): string {
  const text = copy[english] ?? (pseudo ? stretch(english) : english);
  return args.length ? fill(text, args.map(String)) : text;
}

/** A count-dependent text. Translations use the key `<other>|<category>` (one, few, many, other), like moth-core's `tr_plural`. */
export function tp(n: number, one: string, other: string, ...args: (string | number)[]): string {
  const hit = copy[`${other}|${rules.select(n)}`] ?? (n === 1 ? undefined : copy[`${other}|other`]);
  const text = hit ?? t(n === 1 ? one : other);
  return fill(text, [String(n), ...args.map(String)]);
}

export function fill(text: string, args: string[]): string {
  let next = 0;
  const korean = lang === "ko";
  return text.replace(korean ? KO_SLOT : SLOT, (slot, n: string, second: string | undefined, third: string | undefined) => {
    const at = n === "" ? next++ : Number(n) - 1;
    if (!(at >= 0 && at < args.length)) return slot;
    const value = args[at] as string;
    const pair = korean ? second : undefined;
    const dot = korean ? third : second;
    if (typeof pair === "string") return value + josa(value, pair) + (dot ?? "");
    return value + (dot && !value.endsWith(".") ? dot : "");
  });
}

const SLOT = /\{(\d*)\}(\.(?!\.))?/g;
const KO_PAIRS: Record<string, [string, string]> = { "을(를)": ["을", "를"], "를(을)": ["을", "를"], "이(가)": ["이", "가"], "가(이)": ["이", "가"], "은(는)": ["은", "는"], "는(은)": ["은", "는"], "과(와)": ["과", "와"], "와(과)": ["과", "와"], "(으)로": ["으로", "로"] };
const KO_SLOT = new RegExp(`\\{(\\d*)\\}(${Object.keys(KO_PAIRS).map((k) => k.replace(/[()]/g, "\\$&")).join("|")})?(\\.(?!\\.))?`, "g");
const DIGIT_FINAL = [21, 8, 0, 16, 0, 0, 1, 8, 8, 0];

/** Korean particle after a filled-in word: the form for a final consonant or the one without, as Korean speakers read the word's last syllable, digit or letter. */
export function josa(word: string, pair: string): string {
  const [hard, soft] = KO_PAIRS[pair] ?? [pair, pair];
  const core = word.replace(/[^\p{L}\p{N}]+$/u, "");
  const last = [...core].pop();
  if (!last) return pair;
  const code = last.charCodeAt(0);
  const final = code >= 0xac00 && code <= 0xd7a3 ? (code - 0xac00) % 28 : /\d/.test(last) ? (DIGIT_FINAL[Number(last)] as number) : /ng$/i.test(core) ? 21 : /[lmn]/i.test(last) ? (/l/i.test(last) ? 8 : 16) : 0;
  return final === 0 || (pair === "(으)로" && final === 8) ? soft : hard;
}

const ACCENT: Record<string, string> = { a: "á", e: "é", i: "í", o: "ö", u: "ü", A: "Å", E: "É", O: "Ø", n: "ñ", c: "ç", s: "š" };

function stretch(english: string): string {
  const parts = english.split(/(\{\d*\})/);
  const body = parts.map((p) => (p.startsWith("{") ? p : p.replace(/[aeiouAEOncs]/g, (ch) => ACCENT[ch] ?? ch))).join("");
  const pad = "·".repeat(Math.max(2, Math.round(english.length * 0.4)));
  return `${body} ${pad}`;
}
