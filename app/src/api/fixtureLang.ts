const files = import.meta.glob<unknown>("./fixtures/i18n/*/*.json", { eager: true, import: "default" });

/** A view built in the `?lang=` language by moth-core's `write_language_scenes`, for checking translated layouts in dev. */
export function inLang<T>(name: string): T | null {
  const lang = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("lang");
  const view = lang ? files[`./fixtures/i18n/${lang}/${name}.json`] : undefined;
  return view ? (structuredClone(view) as T) : null;
}
