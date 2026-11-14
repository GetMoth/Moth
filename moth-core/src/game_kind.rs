//! What an owned entry is: a game, or something a store lists next to games (a soundtrack, DLC,
//! an engine, a wallpaper app). Pure: store metadata and names in, a verdict out. Metadata
//! decides first; name rules are the offline fallback. Rationale: src-tauri/README.md
//! "Games and not-games".

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::stores::Store;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "GameKind"))]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Game,
    Dlc,
    Soundtrack,
    Tool,
    Engine,
    Media,
    Demo,
    OtherNongame,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Game, Kind::Dlc, Kind::Soundtrack, Kind::Tool, Kind::Engine, Kind::Media, Kind::Demo, Kind::OtherNongame];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Game => "game",
            Kind::Dlc => "dlc",
            Kind::Soundtrack => "soundtrack",
            Kind::Tool => "tool",
            Kind::Engine => "engine",
            Kind::Media => "media",
            Kind::Demo => "demo",
            Kind::OtherNongame => "other_nongame",
        }
    }

    /// An unknown key reads as a game: garbage in storage never hides anything.
    pub fn from_key(key: &str) -> Kind {
        Kind::ALL.into_iter().find(|k| k.key() == key).unwrap_or(Kind::Game)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Game => "Game",
            Kind::Dlc => "DLC",
            Kind::Soundtrack => "Soundtrack",
            Kind::Tool => "Tool",
            Kind::Engine => "Engine",
            Kind::Media => "Media",
            Kind::Demo => "Demo",
            Kind::OtherNongame => "Not a game",
        }
    }

    /// Kept out of the Library, Tonight, Up next and the counts until the person says otherwise.
    /// A demo is playable, so it stays (labelled).
    pub fn hidden_by_default(self) -> bool {
        !matches!(self, Kind::Game | Kind::Demo)
    }
}

/// Whether a game with several store copies counts as a game: only when some copy is not hidden.
/// A group is left out only if every copy is a not-game, so one stray soundtrack or mis-named copy
/// cannot hide the rest. Feed it effective kinds (the person's call already applied). An empty
/// group counts: nothing is known against it.
pub fn group_counts_as_game(kinds: impl IntoIterator<Item = Kind>) -> bool {
    group_has_visible_copy(kinds.into_iter().map(Kind::hidden_by_default))
}

/// `group_counts_as_game` over per-copy "hidden" flags (a copy's effective verdict).
pub fn group_has_visible_copy(hidden: impl IntoIterator<Item = bool>) -> bool {
    let mut any = false;
    for h in hidden {
        if !h {
            return true;
        }
        any = true;
    }
    !any
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn key(self) -> &'static str {
        match self {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
        }
    }
}

/// What decided the kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Store,
    Name,
    Genres,
    Library,
    Default,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Store => "store",
            Source::Name => "name",
            Source::Genres => "genres",
            Source::Library => "library",
            Source::Default => "default",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub kind: Kind,
    pub confidence: Confidence,
    pub source: Source,
    /// "Soundtrack", "Tech test": the one line the Not games filter shows. Empty for a game.
    pub reason: String,
}

impl Verdict {
    fn new(kind: Kind, confidence: Confidence, source: Source, reason: &str) -> Verdict {
        Verdict { kind, confidence, source, reason: reason.to_string() }
    }

    fn game(confidence: Confidence, source: Source) -> Verdict {
        Verdict::new(Kind::Game, confidence, source, "")
    }

    fn of_kind(kind: Kind, confidence: Confidence, source: Source) -> Verdict {
        Verdict::new(kind, confidence, source, kind.label())
    }
}

/// What a store said about an entry, kept as received so a later rule change can reclassify offline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreMeta {
    /// Steam's `appdetails.type`, itch.io's `classification`, GOG's `gog_game`/`gog_movie` tags.
    pub store_type: Option<String>,
    /// Epic catalog category paths (`games`, `addons/durable`, ...).
    pub categories: Vec<String>,
    /// Title of the base game, when the store names one (Epic `mainGameItem`).
    pub parent: Option<String>,
}

impl StoreMeta {
    pub fn is_empty(&self) -> bool {
        self.store_type.is_none() && self.categories.is_empty() && self.parent.is_none()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> StoreMeta {
        serde_json::from_str(text).unwrap_or_default()
    }
}

fn text_of(v: Option<&Value>) -> Option<String> {
    let t = v?.as_str()?.trim().to_lowercase();
    (!t.is_empty()).then_some(t)
}

/// Steam `appdetails` data: `{"type": "game" | "dlc" | "music" | ...}`.
pub fn steam_meta(data: &Value) -> StoreMeta {
    StoreMeta { store_type: text_of(data.get("type")), ..Default::default() }
}

/// One Epic catalog item: `categories: [{path}]` and, for add-ons, `mainGameItem: {title}`.
pub fn epic_meta(item: &Value) -> StoreMeta {
    let categories = item
        .get("categories")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|c| text_of(c.get("path"))).collect())
        .unwrap_or_default();
    let parent = item.get("mainGameItem").filter(|m| m.is_object()).map(|m| text_of(m.get("title")).unwrap_or_default());
    StoreMeta { store_type: None, categories, parent }
}

/// A GOG library product: `isGame`/`isMovie` flags when it sends them.
pub fn gog_meta(product: &Value) -> StoreMeta {
    let flag = |k: &str| product.get(k).and_then(Value::as_bool);
    let store_type = match (flag("isMovie"), flag("isGame")) {
        (Some(true), _) => Some("movie".to_string()),
        (_, Some(false)) => Some("not_game".to_string()),
        (_, Some(true)) => Some("game".to_string()),
        _ => None,
    };
    StoreMeta { store_type, ..Default::default() }
}

/// An itch.io game object: `classification` is `game`, `tool`, `assets`, `soundtrack`, `book`, ...
pub fn itch_meta(game: &Value) -> StoreMeta {
    StoreMeta { store_type: text_of(game.get("classification")), ..Default::default() }
}

fn from_steam_type(t: &str) -> Option<Verdict> {
    let (kind, confidence) = match t {
        "game" => (Kind::Game, Confidence::High),
        "dlc" => (Kind::Dlc, Confidence::High),
        "music" => (Kind::Soundtrack, Confidence::High),
        "demo" => (Kind::Demo, Confidence::High),
        "video" | "series" | "episode" => (Kind::Media, Confidence::High),
        "application" | "tool" | "software" => (Kind::Tool, Confidence::High),
        "advertising" | "mod" | "hardware" => (Kind::OtherNongame, Confidence::High),
        _ => return None,
    };
    Some(Verdict::of_kind(kind, confidence, Source::Store))
}

fn from_itch_class(t: &str) -> Option<Verdict> {
    let kind = match t {
        "game" | "physical_game" => Kind::Game,
        "tool" => Kind::Tool,
        "soundtrack" => Kind::Soundtrack,
        "book" | "comic" => Kind::Media,
        "assets" | "game_mod" => Kind::OtherNongame,
        _ => return None,
    };
    Some(Verdict::of_kind(kind, Confidence::High, Source::Store))
}

fn from_gog_tag(t: &str) -> Option<Verdict> {
    let kind = match t {
        "game" => Kind::Game,
        "movie" => Kind::Media,
        "not_game" => Kind::OtherNongame,
        _ => return None,
    };
    Some(Verdict::of_kind(kind, Confidence::High, Source::Store))
}

fn category_starts(categories: &[String], prefix: &str) -> bool {
    categories.iter().any(|c| c == prefix || c.starts_with(&format!("{prefix}/")))
}

/// Epic's catalog. An add-on beats `games` (an add-on can carry both); `applications` alone says
/// nothing, because many base games list only that.
fn from_epic(meta: &StoreMeta) -> Option<Verdict> {
    let c = &meta.categories;
    let verdict = |k: Kind, conf: Confidence| Some(Verdict::of_kind(k, conf, Source::Store));
    if meta.parent.as_deref().is_some_and(|p| !p.is_empty()) || category_starts(c, "addons") || category_starts(c, "digitalextras") {
        return verdict(Kind::Dlc, Confidence::High);
    }
    if category_starts(c, "engines") {
        return verdict(Kind::Engine, Confidence::High);
    }
    if category_starts(c, "games") {
        return verdict(Kind::Game, Confidence::High);
    }
    if category_starts(c, "editors") || category_starts(c, "software") {
        return verdict(Kind::Tool, Confidence::Medium);
    }
    None
}

fn from_store(store: Store, meta: &StoreMeta) -> Option<Verdict> {
    let t = meta.store_type.as_deref();
    match store {
        Store::Steam => from_steam_type(t?),
        Store::Itch => from_itch_class(t?),
        Store::Gog => from_gog_tag(t?),
        Store::Epic => from_epic(meta),
        _ => None,
    }
}

/// Lower-case alphanumeric words: "4.27-Chaos" is `4 27 chaos`, "Pre-Order" is `pre order`.
pub fn tokens(name: &str) -> Vec<String> {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(String::from).collect()
}

fn has_phrase(words: &[String], phrase: &[&str]) -> bool {
    !phrase.is_empty() && words.windows(phrase.len()).any(|w| w.iter().zip(phrase).all(|(a, b)| a == b))
}

struct Rule {
    phrase: &'static [&'static str],
    kind: Kind,
    reason: &'static str,
}

const fn rule(phrase: &'static [&'static str], kind: Kind, reason: &'static str) -> Rule {
    Rule { phrase, kind, reason }
}

/// Whole-word phrases, first match wins. A single common word ("content", "tool", "editor", "beta",
/// "playtest", "costume") is never a rule on its own: it would hide real games.
const RULES: &[Rule] = &[
    rule(&["wallpaper", "engine"], Kind::Tool, "Tool"),
    rule(&["soundtrack"], Kind::Soundtrack, "Soundtrack"),
    rule(&["ost"], Kind::Soundtrack, "Soundtrack"),
    rule(&["original", "score"], Kind::Soundtrack, "Soundtrack"),
    rule(&["artbook"], Kind::Media, "Media"),
    rule(&["art", "book"], Kind::Media, "Media"),
    rule(&["wallpaper"], Kind::Media, "Media"),
    rule(&["wallpapers"], Kind::Media, "Media"),
    rule(&["ebook"], Kind::Media, "Media"),
    rule(&["e", "book"], Kind::Media, "Media"),
    rule(&["making", "of"], Kind::Media, "Media"),
    rule(&["behind", "the", "scenes"], Kind::Media, "Media"),
    rule(&["dedicated", "server"], Kind::Tool, "Tool"),
    rule(&["sdk"], Kind::Tool, "Tool"),
    rule(&["modding", "tools"], Kind::Tool, "Tool"),
    rule(&["mod", "tools"], Kind::Tool, "Tool"),
    rule(&["authoring", "tools"], Kind::Tool, "Tool"),
    rule(&["creation", "kit"], Kind::Tool, "Tool"),
    rule(&["level", "editor"], Kind::Tool, "Tool"),
    rule(&["map", "editor"], Kind::Tool, "Tool"),
    rule(&["season", "pass"], Kind::Dlc, "DLC"),
    rule(&["expansion", "pass"], Kind::Dlc, "DLC"),
    rule(&["pre", "order", "bonus"], Kind::Dlc, "DLC"),
    rule(&["preorder", "bonus"], Kind::Dlc, "DLC"),
    rule(&["character", "pack"], Kind::Dlc, "DLC"),
    rule(&["costume", "pack"], Kind::Dlc, "DLC"),
    rule(&["outfit", "pack"], Kind::Dlc, "DLC"),
    rule(&["skin", "pack"], Kind::Dlc, "DLC"),
    rule(&["cosmetic", "pack"], Kind::Dlc, "DLC"),
    rule(&["supporter", "pack"], Kind::Dlc, "DLC"),
    rule(&["deluxe", "content"], Kind::Dlc, "DLC"),
    rule(&["bonus", "content"], Kind::Dlc, "DLC"),
    rule(&["digital", "extras"], Kind::Dlc, "DLC"),
    rule(&["upgrade", "pack"], Kind::Dlc, "DLC"),
    rule(&["dlc"], Kind::Dlc, "DLC"),
    rule(&["tech", "beta"], Kind::OtherNongame, "Tech test"),
    rule(&["tech", "test"], Kind::OtherNongame, "Tech test"),
    rule(&["technical", "test"], Kind::OtherNongame, "Tech test"),
    rule(&["technical", "beta"], Kind::OtherNongame, "Tech test"),
    rule(&["demo"], Kind::Demo, "Demo"),
];

const ENGINE_WORDS: [&str; 9] = ["unreal", "engine", "chaos", "launcher", "editor", "preview", "ue", "ue4", "ue5"];
const UE_SUFFIX_WORDS: [&str; 7] = ["chaos", "release", "preview", "source", "launcher", "editor", "engine"];

fn is_number(t: &str) -> bool {
    t.bytes().all(|b| b.is_ascii_digit())
}

/// "Unreal Engine", "Unreal Engine Chaos", "Godot Engine 4": nothing but the engine's own words.
fn is_engine_name(words: &[String]) -> bool {
    let only = |allowed: &[&str]| words.iter().all(|w| allowed.contains(&w.as_str()) || is_number(w));
    (has_phrase(words, &["unreal", "engine"]) && only(&ENGINE_WORDS)) || (has_phrase(words, &["godot", "engine"]) && only(&["godot", "engine"]))
}

/// An engine version used as a library entry: "4.27-Chaos", "5.3".
fn is_engine_version(name: &str, words: &[String]) -> bool {
    let starts_versioned = name.trim_start().split_once('.').is_some_and(|(a, rest)| is_number(a) && rest.chars().next().is_some_and(|c| c.is_ascii_digit()));
    starts_versioned && words.len() >= 2 && is_number(&words[0]) && is_number(&words[1]) && words[2..].len() <= 2 && words[2..].iter().all(|w| UE_SUFFIX_WORDS.contains(&w.as_str()))
}

fn from_name(name: &str) -> Option<Verdict> {
    let words = tokens(name);
    if is_engine_name(&words) || is_engine_version(name, &words) {
        return Some(Verdict::new(Kind::Engine, Confidence::Medium, Source::Name, "Engine"));
    }
    RULES.iter().find(|r| has_phrase(&words, r.phrase)).map(|r| Verdict::new(r.kind, Confidence::Medium, Source::Name, r.reason))
}

/// Steam's software genres. A game whose genres are all of these is an application.
const SOFTWARE_GENRES: [&str; 8] = [
    "utilities",
    "animation & modeling",
    "audio production",
    "design & illustration",
    "photo editing",
    "video production",
    "web publishing",
    "software training",
];

fn from_genres(store: Store, genres: &[String]) -> Option<Verdict> {
    let software = !genres.is_empty() && genres.iter().all(|g| SOFTWARE_GENRES.contains(&g.trim().to_lowercase().as_str()));
    (store == Store::Steam && software).then(|| Verdict::new(Kind::Tool, Confidence::Medium, Source::Genres, "Tool"))
}

/// One entry on its own: store metadata first, then names, then Steam's genres.
pub fn classify(store: Store, name: &str, meta: &StoreMeta, genres: &[String]) -> Verdict {
    let from_store = from_store(store, meta);
    if let Some(v) = from_store.clone().filter(|v| v.kind != Kind::Game) {
        return refine(v, name);
    }
    let named = from_name(name);
    match from_store {
        Some(game) => named.filter(|n| matches!(n.kind, Kind::Tool | Kind::Engine | Kind::OtherNongame)).or_else(|| from_genres(store, genres)).unwrap_or(game),
        None => named.or_else(|| from_genres(store, genres)).unwrap_or_else(|| Verdict::game(Confidence::Low, Source::Default)),
    }
}

/// A store that only says "add-on" or "not a game" is made more exact by the name: an add-on called
/// "... Soundtrack" is a soundtrack.
fn refine(v: Verdict, name: &str) -> Verdict {
    if !matches!(v.kind, Kind::Dlc | Kind::OtherNongame) {
        return v;
    }
    match from_name(name).filter(|n| matches!(n.kind, Kind::Soundtrack | Kind::Media | Kind::Tool | Kind::Engine)) {
        Some(n) => Verdict::of_kind(n.kind, v.confidence, Source::Store),
        None => v,
    }
}

pub struct KindIn<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    pub meta: &'a StoreMeta,
    pub genres: &'a [String],
}

/// Words that follow a game's name on its add-on entries: "Death Stranding Content".
/// A bare number or roman numeral is a sequel ("Portal 2"), so a tail needs at least one of these.
const ADDON_TAIL: [&str; 17] = [
    "content", "contents", "extra", "extras", "bonus", "pack", "dlc", "addon", "expansion", "season", "pass", "soundtrack", "ost", "bundle", "upgrade", "pre", "order",
];

/// Words that may sit inside an add-on tail ("Deluxe Upgrade") but never make one alone.
const ADDON_FILLER: [&str; 3] = ["deluxe", "digital", "edition"];

struct Index {
    words: Vec<Vec<String>>,
    by_first: HashMap<String, Vec<usize>>,
}

fn index(items: &[KindIn], verdicts: &[Verdict]) -> Index {
    let words: Vec<Vec<String>> = items.iter().map(|i| tokens(i.name)).collect();
    let mut by_first: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, w) in words.iter().enumerate().filter(|(i, w)| verdicts[*i].kind == Kind::Game && !w.is_empty()) {
        by_first.entry(w[0].clone()).or_default().push(i);
    }
    Index { words, by_first }
}

/// The owned game whose name is a whole-word prefix of entry `i`'s name (the longest one), or the
/// game the store names as its base.
fn parent_of(i: usize, items: &[KindIn], ix: &Index, tail_ok: impl Fn(&[String]) -> bool) -> Option<usize> {
    let mine = &ix.words[i];
    if let Some(base) = items[i].meta.parent.as_deref().filter(|p| !p.is_empty()) {
        let base = tokens(base);
        if let Some(p) = ix.by_first.get(base.first()?).and_then(|c| c.iter().copied().find(|&c| c != i && ix.words[c] == base)) {
            return Some(p);
        }
    }
    let candidates = ix.by_first.get(mine.first()?)?;
    candidates
        .iter()
        .copied()
        .filter(|&c| c != i && ix.words[c].len() < mine.len() && mine.starts_with(&ix.words[c]) && tail_ok(&mine[ix.words[c].len()..]))
        .max_by_key(|&c| ix.words[c].len())
}

/// Classifies a whole library. After each entry's own verdict, an entry nothing else flagged that is
/// an owned game's name plus add-on words ("Death Stranding Content") becomes DLC.
pub fn classify_library(items: &[KindIn]) -> Vec<Verdict> {
    let mut verdicts: Vec<Verdict> = items.iter().map(|i| classify(Store::of(i.appid), i.name, i.meta, i.genres)).collect();
    let ix = index(items, &verdicts);
    let tail_is_addon = |tail: &[String]| {
        tail.iter().any(|t| ADDON_TAIL.contains(&t.as_str())) && tail.iter().all(|t| ADDON_TAIL.contains(&t.as_str()) || ADDON_FILLER.contains(&t.as_str()) || is_number(t))
    };
    let addons: Vec<usize> = (0..items.len()).filter(|&i| verdicts[i].kind == Kind::Game && verdicts[i].source == Source::Default && parent_of(i, items, &ix, tail_is_addon).is_some()).collect();
    for i in addons {
        verdicts[i] = Verdict::new(Kind::Dlc, Confidence::Medium, Source::Library, "DLC");
    }
    verdicts
}

/// For each entry that is not a game, the owned game it belongs to (by the store's base-game title,
/// else by sharing the game's name as a prefix). `None` for games and for entries with no parent.
pub fn parents(items: &[KindIn], verdicts: &[Verdict]) -> Vec<Option<usize>> {
    let ix = index(items, verdicts);
    (0..items.len())
        .map(|i| if matches!(verdicts[i].kind, Kind::Game | Kind::Demo) { None } else { parent_of(i, items, &ix, |tail| !tail.is_empty()) })
        .collect()
}

/// The part of `name` after the parent's own words, in the original casing, title-cased when the
/// store shouted it ("DIGITAL SOUNDTRACK" becomes "Digital Soundtrack").
pub fn child_label(parent: &str, name: &str) -> String {
    let parent_words = tokens(parent);
    let skip = if tokens(name).starts_with(&parent_words) { parent_words.len() } else { 0 };
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).skip(skip).collect();
    let shouted = words.iter().any(|w| w.chars().any(char::is_alphabetic)) && words.iter().all(|w| w.chars().all(|c| !c.is_lowercase()));
    let cased = |w: &str| {
        let mut cs = w.chars();
        cs.next().map(|f| f.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase()).unwrap_or_default()
    };
    words.iter().map(|w| if shouted { cased(w) } else { (*w).to_string() }).collect::<Vec<_>>().join(" ")
}

/// The person's own call on an entry, which always beats the classifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "GameKindChoice"))]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Game,
    NotGame,
}

impl Choice {
    pub fn key(self) -> &'static str {
        match self {
            Choice::Game => "game",
            Choice::NotGame => "not_game",
        }
    }

    pub fn from_key(key: &str) -> Option<Choice> {
        match key {
            "game" => Some(Choice::Game),
            "not_game" => Some(Choice::NotGame),
            _ => None,
        }
    }
}

/// What the app acts on for one entry: the kind with the person's call applied, and its add-ons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindState {
    pub effective: Effective,
    /// "Content", "Digital Soundtrack": the not-game entries that belong to this game.
    pub includes: Vec<String>,
}

impl Default for KindState {
    fn default() -> Self {
        KindState { effective: effective(Kind::Game, "", None), includes: vec![] }
    }
}

/// What the app acts on: the classifier's kind with the person's choice applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effective {
    pub kind: Kind,
    pub reason: String,
    pub hidden: bool,
    pub by_user: bool,
}

pub fn effective(kind: Kind, reason: &str, choice: Option<Choice>) -> Effective {
    match choice {
        Some(Choice::Game) => Effective { kind: Kind::Game, reason: String::new(), hidden: false, by_user: true },
        Some(Choice::NotGame) if kind.hidden_by_default() => Effective { kind, reason: reason.to_string(), hidden: true, by_user: true },
        Some(Choice::NotGame) => Effective { kind: Kind::OtherNongame, reason: "Marked by you".to_string(), hidden: true, by_user: true },
        None => Effective { kind, reason: if kind == Kind::Game { String::new() } else { reason.to_string() }, hidden: kind.hidden_by_default(), by_user: false },
    }
}

#[cfg(test)]
mod tests;
