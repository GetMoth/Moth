use std::collections::HashMap;
use std::sync::OnceLock;

mod fmt;
mod phrase;
pub(crate) mod helpers;
mod plural;

pub use fmt::{day_label, day_label_dow, day_range, decimal, group, group_separator, month_short, weekday_in_sentence, weekday_short};
pub use phrase::{day_phrase, day_phrase_dow, in_month, joins_date, DatePrep};

pub use plural::{plural_category, PluralCategory};

macro_rules! languages {
    ($($variant:ident => $code:literal, $name:literal, $rtl:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
        pub enum Lang {
            #[default]
            $($variant,)*
        }

        impl Lang {
            pub const ALL: &'static [Lang] = &[$(Lang::$variant,)*];

            pub fn code(self) -> &'static str {
                match self { $(Lang::$variant => $code,)* }
            }

            pub fn native_name(self) -> &'static str {
                match self { $(Lang::$variant => $name,)* }
            }

            pub fn rtl(self) -> bool {
                match self { $(Lang::$variant => $rtl,)* }
            }

            pub fn from_code(code: &str) -> Option<Lang> {
                let code = code.trim().to_ascii_lowercase().replace('_', "-");
                let base = code.split('-').next().unwrap_or("");
                Lang::ALL.iter().copied().find(|l| l.code() == code).or_else(|| Lang::ALL.iter().copied().find(|l| l.code() == base))
            }
        }
    };
}

languages! {
    English => "en", "English", false;
    German => "de", "Deutsch", false;
    French => "fr", "Français", false;
    Spanish => "es", "Español", false;
    Portuguese => "pt", "Português", false;
    Italian => "it", "Italiano", false;
    Dutch => "nl", "Nederlands", false;
    Polish => "pl", "Polski", false;
    Czech => "cs", "Čeština", false;
    Swedish => "sv", "Svenska", false;
    Norwegian => "nb", "Norsk", false;
    Danish => "da", "Dansk", false;
    Finnish => "fi", "Suomi", false;
    Turkish => "tr", "Türkçe", false;
    Russian => "ru", "Русский", false;
    Ukrainian => "uk", "Українська", false;
    Serbian => "sr", "Srpski", false;
    Japanese => "ja", "日本語", false;
    Korean => "ko", "한국어", false;
    Chinese => "zh", "简体中文", false;
    Arabic => "ar", "العربية", true;
    Hebrew => "he", "עברית", true;
    Indonesian => "id", "Bahasa Indonesia", false;
    Vietnamese => "vi", "Tiếng Việt", false;
    Hungarian => "hu", "Magyar", false;
    Latvian => "lv", "Latviešu", false;
    Estonian => "et", "Eesti", false;
}

pub const AUTO: &str = "auto";

pub fn resolve(setting: &str, device: Option<Lang>) -> Lang {
    if setting == AUTO {
        return device.unwrap_or_default();
    }
    Lang::from_code(setting).unwrap_or_default()
}

fn source(lang: Lang) -> &'static str {
    match lang {
        Lang::English => "{}",
        Lang::German => include_str!("catalogues/de.json"),
        Lang::French => include_str!("catalogues/fr.json"),
        Lang::Spanish => include_str!("catalogues/es.json"),
        Lang::Portuguese => include_str!("catalogues/pt.json"),
        Lang::Italian => include_str!("catalogues/it.json"),
        Lang::Dutch => include_str!("catalogues/nl.json"),
        Lang::Polish => include_str!("catalogues/pl.json"),
        Lang::Czech => include_str!("catalogues/cs.json"),
        Lang::Swedish => include_str!("catalogues/sv.json"),
        Lang::Norwegian => include_str!("catalogues/nb.json"),
        Lang::Danish => include_str!("catalogues/da.json"),
        Lang::Finnish => include_str!("catalogues/fi.json"),
        Lang::Turkish => include_str!("catalogues/tr.json"),
        Lang::Russian => include_str!("catalogues/ru.json"),
        Lang::Ukrainian => include_str!("catalogues/uk.json"),
        Lang::Serbian => include_str!("catalogues/sr.json"),
        Lang::Japanese => include_str!("catalogues/ja.json"),
        Lang::Korean => include_str!("catalogues/ko.json"),
        Lang::Chinese => include_str!("catalogues/zh.json"),
        Lang::Arabic => include_str!("catalogues/ar.json"),
        Lang::Hebrew => include_str!("catalogues/he.json"),
        Lang::Indonesian => include_str!("catalogues/id.json"),
        Lang::Vietnamese => include_str!("catalogues/vi.json"),
        Lang::Hungarian => include_str!("catalogues/hu.json"),
        Lang::Latvian => include_str!("catalogues/lv.json"),
        Lang::Estonian => include_str!("catalogues/et.json"),
    }
}

fn ui_source(lang: Lang) -> &'static str {
    match lang {
        Lang::English => "{}",
        Lang::German => include_str!("catalogues/ui/de.json"),
        Lang::French => include_str!("catalogues/ui/fr.json"),
        Lang::Spanish => include_str!("catalogues/ui/es.json"),
        Lang::Portuguese => include_str!("catalogues/ui/pt.json"),
        Lang::Italian => include_str!("catalogues/ui/it.json"),
        Lang::Dutch => include_str!("catalogues/ui/nl.json"),
        Lang::Polish => include_str!("catalogues/ui/pl.json"),
        Lang::Czech => include_str!("catalogues/ui/cs.json"),
        Lang::Swedish => include_str!("catalogues/ui/sv.json"),
        Lang::Norwegian => include_str!("catalogues/ui/nb.json"),
        Lang::Danish => include_str!("catalogues/ui/da.json"),
        Lang::Finnish => include_str!("catalogues/ui/fi.json"),
        Lang::Turkish => include_str!("catalogues/ui/tr.json"),
        Lang::Russian => include_str!("catalogues/ui/ru.json"),
        Lang::Ukrainian => include_str!("catalogues/ui/uk.json"),
        Lang::Serbian => include_str!("catalogues/ui/sr.json"),
        Lang::Japanese => include_str!("catalogues/ui/ja.json"),
        Lang::Korean => include_str!("catalogues/ui/ko.json"),
        Lang::Chinese => include_str!("catalogues/ui/zh.json"),
        Lang::Arabic => include_str!("catalogues/ui/ar.json"),
        Lang::Hebrew => include_str!("catalogues/ui/he.json"),
        Lang::Indonesian => include_str!("catalogues/ui/id.json"),
        Lang::Vietnamese => include_str!("catalogues/ui/vi.json"),
        Lang::Hungarian => include_str!("catalogues/ui/hu.json"),
        Lang::Latvian => include_str!("catalogues/ui/lv.json"),
        Lang::Estonian => include_str!("catalogues/ui/et.json"),
    }
}

fn views_source(lang: Lang) -> &'static str {
    match lang {
        Lang::English => "{}",
        Lang::German => include_str!("catalogues/views/de.json"),
        Lang::French => include_str!("catalogues/views/fr.json"),
        Lang::Spanish => include_str!("catalogues/views/es.json"),
        Lang::Portuguese => include_str!("catalogues/views/pt.json"),
        Lang::Italian => include_str!("catalogues/views/it.json"),
        Lang::Dutch => include_str!("catalogues/views/nl.json"),
        Lang::Polish => include_str!("catalogues/views/pl.json"),
        Lang::Czech => include_str!("catalogues/views/cs.json"),
        Lang::Swedish => include_str!("catalogues/views/sv.json"),
        Lang::Norwegian => include_str!("catalogues/views/nb.json"),
        Lang::Danish => include_str!("catalogues/views/da.json"),
        Lang::Finnish => include_str!("catalogues/views/fi.json"),
        Lang::Turkish => include_str!("catalogues/views/tr.json"),
        Lang::Russian => include_str!("catalogues/views/ru.json"),
        Lang::Ukrainian => include_str!("catalogues/views/uk.json"),
        Lang::Serbian => include_str!("catalogues/views/sr.json"),
        Lang::Japanese => include_str!("catalogues/views/ja.json"),
        Lang::Korean => include_str!("catalogues/views/ko.json"),
        Lang::Chinese => include_str!("catalogues/views/zh.json"),
        Lang::Arabic => include_str!("catalogues/views/ar.json"),
        Lang::Hebrew => include_str!("catalogues/views/he.json"),
        Lang::Indonesian => include_str!("catalogues/views/id.json"),
        Lang::Vietnamese => include_str!("catalogues/views/vi.json"),
        Lang::Hungarian => include_str!("catalogues/views/hu.json"),
        Lang::Latvian => include_str!("catalogues/views/lv.json"),
        Lang::Estonian => include_str!("catalogues/views/et.json"),
    }
}

fn merged(lang: Lang) -> HashMap<String, String> {
    let mut all: HashMap<String, String> = serde_json::from_str(source(lang)).unwrap_or_default();
    all.extend(serde_json::from_str::<HashMap<String, String>>(views_source(lang)).unwrap_or_default());
    all.extend(serde_json::from_str::<HashMap<String, String>>(ui_source(lang)).unwrap_or_default());
    all
}

pub fn catalogue(lang: Lang) -> &'static HashMap<String, String> {
    static ALL: OnceLock<Vec<HashMap<String, String>>> = OnceLock::new();
    let all = ALL.get_or_init(|| Lang::ALL.iter().map(|l| merged(*l)).collect());
    let at = Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0);
    &all[at]
}

/// The catalogue entries the screens use for their own fixed labels (the `ui` catalogue files only).
pub fn ui_copy(lang: Lang) -> std::collections::BTreeMap<String, String> {
    serde_json::from_str(ui_source(lang)).unwrap_or_default()
}

/// Marks an English text kept in data (a `static` table) as a catalogue key, so `scripts/rust_keys.mjs`
/// finds it; the text is looked up later with `tr`. It returns the text unchanged.
pub const fn i18n_key(english: &'static str) -> &'static str {
    english
}

/// The translation of an English source text, or the English text itself when there is none.
pub fn tr(lang: Lang, english: &str) -> String {
    catalogue(lang).get(english).cloned().unwrap_or_else(|| english.to_string())
}

/// `tr` for a text with `{}` slots, filled in order from `args`.
pub fn tr_with(lang: Lang, english: &str, args: &[&str]) -> String {
    let out = fill(&tr(lang, english), args);
    if lang == Lang::Korean { helpers::korean_particles(&out) } else { out }
}

/// A count-dependent text: the catalogue key is `english_one` / `english_other` plus the CLDR category suffix
/// (`|one`, `|few`, `|many`, `|other` ...) and falls back to `other`, then to the English argument.
pub fn tr_plural(lang: Lang, n: i64, one: &str, other: &str) -> String {
    tr_plural_with(lang, n, one, other, &[])
}

/// `tr_plural` for a whole sentence with more slots: the count fills the first slot, `args` the ones after it.
pub fn tr_plural_with(lang: Lang, n: i64, one: &str, other: &str, args: &[&str]) -> String {
    plural_text(lang, n, &n.to_string(), one, other, args)
}

/// `tr_plural_with` with the count grouped the language's way ("1,250").
pub fn tr_plural_grouped_with(lang: Lang, n: i64, one: &str, other: &str, args: &[&str]) -> String {
    plural_text(lang, n, &group(lang, n), one, other, args)
}

/// The translated text for this count with its slots still empty, for a view that styles each slot itself.
pub fn plural_template(lang: Lang, n: i64, one: &str, other: &str) -> String {
    let english = if n == 1 { one } else { other };
    let cat_key = format!("{other}|{}", plural_category(lang, n).suffix());
    let cat = catalogue(lang);
    let cat_hit = cat.get(&cat_key).or_else(|| if n == 1 { None } else { cat.get(&format!("{other}|other")) });
    cat_hit.cloned().unwrap_or_else(|| tr(lang, english))
}

fn plural_text(lang: Lang, n: i64, shown: &str, one: &str, other: &str, args: &[&str]) -> String {
    let text = plural_template(lang, n, one, other);
    let mut all = Vec::with_capacity(args.len() + 1);
    all.push(shown);
    all.extend_from_slice(args);
    let out = fill(&text, &all);
    if lang == Lang::Korean { helpers::korean_particles(&out) } else { out }
}

fn fill(text: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut next = 0usize;
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            return out;
        };
        let name = &tail[1..end];
        let slot = if name.is_empty() {
            let s = next;
            next += 1;
            Some(s)
        } else {
            name.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        };
        rest = &tail[end + 1..];
        match slot.and_then(|s| args.get(s)) {
            Some(v) => {
                out.push_str(v);
                if v.ends_with('.') && rest.starts_with('.') && !rest.starts_with("..") {
                    rest = &rest[1..];
                }
            }
            None => out.push_str(&tail[..=end]),
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
