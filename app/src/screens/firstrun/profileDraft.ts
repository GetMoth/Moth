const DRAFT = "moth.firstrun.name";

export function readDraft(): string | null {
  try {
    return sessionStorage.getItem(DRAFT);
  } catch {
    return null;
  }
}

export function writeDraft(value: string | null) {
  try {
    if (value === null) sessionStorage.removeItem(DRAFT);
    else sessionStorage.setItem(DRAFT, value);
  } catch {
    return;
  }
}

export const clearDraft = () => writeDraft(null);

const ALIAS: Readonly<Record<string, string>> = { no: "nb", iw: "he", in: "id" };
const SCRIPT: Readonly<Record<string, string>> = { zh: "Hans" };

function scriptOf(locale: Intl.Locale): string | undefined {
  if (locale.script) return locale.script;
  try {
    return locale.maximize().script;
  } catch {
    return undefined;
  }
}

/** A device locale as a Moth code, or null when Moth's catalogue is written in another script (zh-TW, zh-HK, zh-Hant are not Moth's Simplified zh). */
export function deviceCode(tag: string | undefined = typeof navigator === "undefined" ? undefined : navigator.language): string | null {
  if (!tag) return null;
  let locale: Intl.Locale;
  try {
    locale = new Intl.Locale(tag.replace(/_/g, "-"));
  } catch {
    return null;
  }
  const base = ALIAS[locale.language] ?? locale.language;
  const script = SCRIPT[base];
  if (script && scriptOf(locale) !== script) return null;
  return base || null;
}
