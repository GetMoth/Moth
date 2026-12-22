use std::collections::{HashMap, HashSet};

use anyhow::Result;
use moth_core::data_io::{plan_import, GameChange, ImportKind, ImportPlan, ImportRow, ImportStatus, ImportSummary, ImportedGame, KnownGame, PlannedRow, Target};
use moth_core::i18n::Lang;
use moth_core::library_import::bottles::BottlesFiles;
use rusqlite::{Connection, OptionalExtension};

use crate::imported_hours::{self, ImportedRow};
use crate::{backup, repo};
use crate::undo::UndoEntry;

/// Local games and every connected store account's library (Steam, itch.io, Xbox): the same set the views show.
pub(super) fn known_games(conn: &Connection) -> Result<Vec<KnownGame>> {
    let mut games = conn
        .prepare("SELECT appid, name, 0 FROM local_games")?
        .query_map([], |r| Ok(KnownGame { appid: r.get(0)?, name: r.get(1)?, store_reports: false }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut owned = conn.prepare("SELECT appid, name, CASE WHEN MAX(playtime_minutes) > 0 THEN 1 ELSE 0 END FROM owned_games WHERE store_account = ?1 GROUP BY appid")?;
    for account in repo::current_shown_buckets(conn)? {
        games.extend(owned.query_map([account], |r| Ok(KnownGame { appid: r.get(0)?, name: r.get(1)?, store_reports: r.get::<_, i64>(2)? == 1 }))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    games.extend(repo::load_shared_only_games(conn)?.into_iter().map(|(appid, (name, minutes))| KnownGame { appid, name, store_reports: minutes > 0 }));
    Ok(games)
}

struct Applied {
    summary: ImportSummary,
    undo: UndoEntry,
}

/// What an import did to one game, kept so Undo can take that game back alone or with the rest.
pub struct GameUndo {
    pub appid: String,
    created: bool,
    wrote_hours: bool,
    hours_before: Option<ImportedRow>,
    prefs: Vec<crate::prefs_rows::Change>,
}

/// Takes back what an import did to these games in one write: the statuses it set, the pre-Moth hours it wrote
/// (the ones it replaced come back), then the games it added.
pub fn undo_games(conn: &Connection, uuid: &str, games: &[GameUndo]) -> Result<()> {
    crate::db::write(conn, |tx| {
        let prefs = crate::set_events::revert_pref_rows(tx, uuid, games.iter().flat_map(|g| g.prefs.iter().cloned()).collect())?;
        let written: Vec<String> = games.iter().filter(|g| g.wrote_hours).map(|g| g.appid.clone()).collect();
        let before: Vec<ImportedRow> = games.iter().filter(|g| g.wrote_hours).filter_map(|g| g.hours_before.clone()).collect();
        imported_hours::restore(tx, uuid, &written, &before)?;
        let created: Vec<String> = games.iter().filter(|g| g.created).map(|g| g.appid.clone()).collect();
        repo::remove_local_games(tx, &created)?;
        if written.is_empty() && created.is_empty() && prefs.flipped == 0 && prefs.blocked > 0 {
            return Err(crate::undo::NothingToUndo.into());
        }
        Ok(())
    })
}

/// The state an import reads from and adds to while it runs.
struct Run<'a> {
    uuid: &'a str,
    today: &'a str,
    had: HashSet<String>,
    created: HashSet<String>,
    added: Vec<(String, String)>,
    before_hours: HashMap<String, f64>,
    hours_replaced: HashSet<String>,
    written: HashSet<String>,
    summary: ImportSummary,
}

fn io_err(e: impl ToString) -> String {
    e.to_string()
}

/// The game a row is about, creating it when it is new. Returns its appid and whether a store reports its hours.
fn resolve_target(conn: &Connection, run: &mut Run, item: &PlannedRow) -> Result<(String, bool), String> {
    match &item.target {
        Target::Existing { appid, store_reports } => {
            run.summary.matched_existing += 1;
            Ok((appid.clone(), *store_reports))
        }
        Target::New => {
            let appid = crate::commands::resolve_or_create_appid(conn, &item.name, None)?;
            if !run.had.contains(&appid) && run.created.insert(appid.clone()) {
                run.added.push((appid.clone(), item.name.clone()));
            }
            run.summary.added_games += 1;
            Ok((appid, false))
        }
    }
}

/// Stores a row's hours as pre-Moth hours, unless the store already reports the game's. Answers what the row did to the game's hours.
fn write_hours(conn: &Connection, run: &mut Run, appid: &str, item: &PlannedRow, store_reports: bool) -> Result<GameChange, String> {
    let Some(hours) = item.hours.filter(|h| *h > 0.0) else { return Ok(GameChange::Matched) };
    if store_reports {
        run.summary.hours_kept_from_store += 1;
        return Ok(GameChange::StoreKept);
    }
    let row = |hours: f64| ImportedRow { appid: appid.to_string(), hours, source: "csv".into(), imported_at: run.today.into() };
    let before = run.before_hours.get(appid).copied().filter(|old| *old != hours);
    if before.is_some() && run.hours_replaced.insert(appid.to_string()) {
        run.summary.hours_replaced += 1;
    }
    imported_hours::upsert(conn, run.uuid, &row(hours)).map_err(io_err)?;
    run.written.insert(appid.to_string());
    run.summary.hours_imported += hours;
    Ok(GameChange::Hours { hours, before })
}

/// Lists a game in the report once: a new game keeps its place under Added, and a later row's hours replace an earlier row's.
fn note_game(games: &mut Vec<ImportedGame>, appid: &str, name: &str, created: bool, change: GameChange) {
    let change = match (created, change) {
        (true, GameChange::Hours { hours, .. }) => GameChange::Added { hours },
        (true, _) => GameChange::Added { hours: 0.0 },
        (false, change) => change,
    };
    match games.iter_mut().find(|g| g.appid == appid) {
        None => games.push(ImportedGame { appid: appid.to_string(), name: name.to_string(), change }),
        Some(_) if change == (GameChange::Added { hours: 0.0 }) || change == GameChange::Matched => {}
        Some(g) => g.change = change,
    }
}

/// Writes a plan: new games, pre-Moth hours (store-reported games keep the store's), and the
/// Finished / Dropped / Wishlist statuses a file carried.
fn apply_plan(conn: &Connection, plan: &ImportPlan, known: &[KnownGame], today: &str) -> Result<Applied, String> {
    let uuid = repo::current_user(conn).map_err(io_err)?;
    let mut run = Run {
        uuid: &uuid,
        today,
        had: repo::load_local_games(conn).map_err(io_err)?.into_keys().collect(),
        created: HashSet::new(),
        added: Vec::new(),
        before_hours: imported_hours::load_by_appid(conn, &uuid).map_err(io_err)?,
        hours_replaced: HashSet::new(),
        written: HashSet::new(),
        summary: ImportSummary { kind: Some(ImportKind::Csv), duplicates: plan.duplicates, ..Default::default() },
    };
    let names: HashMap<&str, &str> = known.iter().map(|g| (g.appid.as_str(), g.name.as_str())).collect();
    let prefs_before = repo::load_prefs(conn, &uuid).map_err(io_err)?;
    let mut prefs = prefs_before.clone();
    let mut wished: HashSet<String> = prefs.wishlist.iter().cloned().collect();
    for item in &plan.items {
        let (appid, store_reports) = resolve_target(conn, &mut run, item)?;
        let change = write_hours(conn, &mut run, &appid, item, store_reports)?;
        apply_status(&mut prefs, &mut wished, &appid, item.status, matches!(item.target, Target::New), today);
        let name = names.get(appid.as_str()).copied().unwrap_or(&item.name);
        note_game(&mut run.summary.games, &appid, name, run.created.contains(&appid), change);
    }
    run.summary.hours_imported = moth_core::numeric::round(run.summary.hours_imported, 2);
    let before: Vec<(String, String)> = known_games(conn).map_err(io_err)?.into_iter().filter(|g| !run.created.contains(&g.appid)).map(|g| (g.appid, g.name)).collect();
    run.summary.maybe_same = moth_core::same_guess::guess_same(&run.added, &before);
    let undo = finish(conn, &run, (prefs_before, prefs))?;
    Ok(Applied { summary: run.summary, undo })
}

/// Saves the changed preferences and builds the import's undo, game by game.
fn finish(conn: &Connection, run: &Run, (before, after): (crate::prefs::Prefs, crate::prefs::Prefs)) -> Result<UndoEntry, String> {
    let mut prefs: HashMap<String, Vec<crate::prefs_rows::Change>> = HashMap::new();
    for c in crate::prefs_rows::changes(&before, &after) {
        prefs.entry(c.parts.first().cloned().unwrap_or_default()).or_default().push(c);
    }
    if serde_json::to_value(&before).ok() != serde_json::to_value(&after).ok() {
        repo::save_prefs(conn, run.uuid, &after).map_err(io_err)?;
    }
    let row = |appid: &str, hours: f64| ImportedRow { appid: appid.to_string(), hours, source: "csv".into(), imported_at: run.today.into() };
    let games = run
        .summary
        .games
        .iter()
        .map(|g| GameUndo {
            created: run.created.contains(&g.appid),
            wrote_hours: run.written.contains(&g.appid),
            hours_before: run.before_hours.get(&g.appid).map(|h| row(&g.appid, *h)),
            prefs: prefs.remove(&g.appid).unwrap_or_default(),
            appid: g.appid.clone(),
        })
        .filter(|g| g.created || g.wrote_hours || !g.prefs.is_empty())
        .collect();
    Ok(UndoEntry::ImportedGames { uuid: run.uuid.to_string(), games })
}

/// A file's status only fills in what you haven't set: it never overrides a choice you made.
fn apply_status(prefs: &mut crate::prefs::Prefs, wished: &mut HashSet<String>, appid: &str, status: Option<ImportStatus>, is_new: bool, today: &str) {
    match status {
        Some(ImportStatus::Finished) => {
            if !prefs.completed.contains_key(appid) {
                prefs.completed.insert(appid.to_string(), today.to_string());
                if !prefs.finished_before_moth.iter().any(|a| a == appid) {
                    prefs.finished_before_moth.push(appid.to_string());
                }
            }
        }
        Some(ImportStatus::Dropped) => {
            prefs.dropped.entry(appid.to_string()).or_insert_with(|| today.to_string());
        }
        Some(ImportStatus::Aside) => {
            if !prefs.completed.contains_key(appid) && !prefs.dropped.contains_key(appid) {
                prefs.set_aside.entry(appid.to_string()).or_insert_with(|| today.to_string());
            }
        }
        Some(ImportStatus::Endless) => {
            if !prefs.completed.contains_key(appid) && !prefs.dropped.contains_key(appid) && !prefs.endless.iter().any(|a| a == appid) {
                prefs.endless.push(appid.to_string());
            }
        }
        Some(ImportStatus::Wishlist) if is_new && wished.insert(appid.to_string()) => {
            prefs.wishlist.push(appid.to_string());
            prefs.wishlist_added.entry(appid.to_string()).or_insert_with(|| today.to_string());
        }
        _ => {}
    }
}

/// A pending held row kept in memory after an import so the person can resolve it inline without re-importing.
#[derive(Debug, Clone)]
pub struct PendingImport {
    pub today: String,
    pub parent_undo: String,
    pub held: Vec<moth_core::data_io::HeldRow>,
}

const MAX_PENDING_IMPORTS: usize = 8;

/// In-memory store of ambiguous import rows awaiting inline resolution in ImportReport.
#[derive(Default)]
pub struct PendingCsvImports {
    entries: std::sync::Mutex<std::collections::VecDeque<(String, PendingImport)>>,
}

impl PendingCsvImports {
    pub fn insert(&self, pending: PendingImport) -> String {
        let token = uuid::Uuid::new_v4().to_string();
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_PENDING_IMPORTS {
            guard.pop_front();
        }
        guard.push_back((token.clone(), pending));
        token
    }

    pub fn get(&self, token: &str, key: &str) -> Option<(String, String, Vec<moth_core::data_io::HeldRow>)> {
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let (_, pending) = guard.iter().find(|(t, _)| t == token)?;
        let rows: Vec<_> = pending.held.iter().filter(|h| h.key == key).cloned().collect();
        if rows.is_empty() { None } else { Some((pending.today.clone(), pending.parent_undo.clone(), rows)) }
    }
}

fn held_matches(held: &[moth_core::data_io::HeldRow], known: &[KnownGame]) -> Vec<moth_core::data_io::HeldMatch> {
    let by_id: HashMap<&str, &KnownGame> = known.iter().map(|g| (g.appid.as_str(), g)).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for h in held {
        if !seen.insert(h.key.clone()) {
            continue;
        }
        let candidates = h
            .candidates
            .iter()
            .map(|appid| moth_core::data_io::HeldMatchCandidate {
                appid: appid.clone(),
                name: by_id.get(appid.as_str()).map(|g| g.name.clone()).unwrap_or_else(|| appid.clone()),
                store: moth_core::stores::Store::of(appid).name().to_string(),
            })
            .collect();
        out.push(moth_core::data_io::HeldMatch { key: h.key.clone(), line: h.line as u32, name: h.row.name.clone(), hours: h.row.hours, candidates });
    }
    out
}

/// Applies an inline resolution for one ambiguous import name: persists the choice (and optional rule),
/// withdraws the matching inbox question, and immediately applies the held row(s) when a copy was chosen.
pub fn resolve_held_rows(
    conn: &mut Connection,
    rows: &[moth_core::data_io::HeldRow],
    choice: &str,
    remember: Option<&str>,
    today: &str,
) -> Result<(bool, String, Option<UndoEntry>), String> {
    let first = rows.first().ok_or_else(|| "that import row is no longer waiting".to_string())?;
    let valid_choice = choice == moth_core::data_io::SKIP_ROW || first.candidates.iter().any(|c| c == choice);
    if !valid_choice {
        return Err(format!("invalid import match choice: {choice}"));
    }
    let scope_allowed = moth_core::choices::process_scope(&format!("csv:{}", first.key));
    let remember_scope = remember.filter(|s| !s.is_empty());
    if let Some(scope) = remember_scope {
        if scope != moth_core::choices::ANY && scope != scope_allowed {
            return Err(format!("invalid remember scope: {scope}"));
        }
    }
    let lang = crate::repo::language(conn);
    let kind_key = moth_core::choices::ChoiceKind::CsvMatch.key();
    let question_id = format!("{kind_key}:{}", first.key);
    crate::db::write_msg(conn, |tx| {
        let prev_settled: Option<String> = tx.query_row("SELECT choice FROM csv_settled WHERE key = ?1", [&first.key], |r| r.get(0)).optional().map_err(io_err)?;
        let rule_undo = if let Some(scope) = remember_scope {
            let prev_rule: Option<String> = tx.query_row("SELECT choice FROM choice_rules WHERE kind = ?1 AND scope = ?2", [kind_key, scope], |r| r.get(0)).optional().map_err(io_err)?;
            Some((kind_key.to_string(), scope.to_string(), prev_rule))
        } else {
            None
        };
        let prev_question: Option<(String, String, String, String, String)> = tx
            .query_row("SELECT id, kind, question, context, raised_at FROM choice_questions WHERE id = ?1", [&question_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()
            .map_err(io_err)?;
        let decision_undo = UndoEntry::CsvMatchDecision { key: first.key.clone(), prev_settled, rule: rule_undo, prev_question };

        tx.execute("INSERT OR REPLACE INTO csv_settled (key, choice) VALUES (?1, ?2)", [&first.key, choice]).map_err(io_err)?;
        if let Some(scope) = remember_scope {
            crate::choice::rules::remember(tx, moth_core::choices::ChoiceKind::CsvMatch, scope, choice).map_err(io_err)?;
        }
        tx.execute("DELETE FROM choice_questions WHERE id = ?1", [&question_id]).map_err(io_err)?;
        if choice == moth_core::data_io::SKIP_ROW {
            return Ok((false, moth_core::i18n::tr(lang, "Skipped"), Some(decision_undo)));
        }
        let known = known_games(tx).map_err(io_err)?;
        let store_reports = known.iter().find(|g| g.appid == choice).is_some_and(|g| g.store_reports);
        let items: Vec<PlannedRow> = rows
            .iter()
            .map(|h| PlannedRow { name: h.row.name.clone(), hours: h.row.hours, status: h.row.status, target: Target::Existing { appid: choice.to_string(), store_reports } })
            .collect();
        let plan = ImportPlan { items, duplicates: 0, held: Vec::new() };
        let applied = apply_plan(tx, &plan, &known, today)?;
        let target_name = known.iter().find(|g| g.appid == choice).map(|g| g.name.as_str()).unwrap_or(&first.row.name);
        let no_game_changes = applied.undo.imported_games().is_empty();
        let toast = if applied.summary.hours_imported > 0.0 {
            moth_core::i18n::tr_with(lang, "Added hours to {}.", &[target_name])
        } else if applied.summary.hours_kept_from_store > 0 && no_game_changes {
            moth_core::i18n::tr(lang, "Kept the store's hours")
        } else {
            moth_core::i18n::tr(lang, "Added")
        };
        let undo = if no_game_changes { decision_undo } else { UndoEntry::Many(vec![decision_undo, applied.undo]) };
        Ok((!no_game_changes, toast, Some(undo)))
    })
}

/// A spreadsheet's rows as pre-Moth hours, also answering the rows held back because their name fits
/// several games.
fn import_rows_held(conn: &mut Connection, rows: &[ImportRow], today: &str) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::SkippedRow>, Vec<moth_core::data_io::HeldRow>), String> {
    crate::db::write_msg(conn, |conn| {
        let known = known_games(conn).map_err(|e| e.to_string())?;
        let first = plan_import(rows, &known, &HashMap::new());
        let settled = crate::choice::csv::settled(conn, &first.held).map_err(io_err)?;
        let plan = if settled.is_empty() { first } else { plan_import(rows, &known, &settled) };
        crate::choice::csv::ask(conn, &plan.held).map_err(io_err)?;
        let held_skipped: Vec<_> = plan
            .held
            .iter()
            .map(|h| moth_core::data_io::SkippedRow { line: h.line as u32, name: h.row.name.clone(), reason: moth_core::i18n::tr(crate::repo::language(conn), "This name fits more than one game you own, so its hours were not added. Answer the question, then import the file again.") })
            .collect();
        let held_ui = held_matches(&plan.held, &known);
        let applied = apply_plan(conn, &plan, &known, today)?;
        Ok((ImportSummary { rows_read: rows.len() as u32, held: held_ui, ..applied.summary }, applied.undo, held_skipped, plan.held))
    })
}

/// An older Library file's `hours` already include what Moth recorded, so a game that has recorded
/// sessions keeps them and takes no hours from the file.
fn drop_hours_already_recorded(conn: &Connection, parsed: &mut moth_core::data_io::ParsedImport) -> Result<(), String> {
    let recorded: HashSet<String> = repo::load_sessions(conn).map_err(io_err)?.into_iter().map(|s| s.appid).collect();
    let mut by_name: HashMap<String, bool> = HashMap::new();
    for g in known_games(conn).map_err(io_err)? {
        *by_name.entry(moth_core::data_io::name_key(&g.name)).or_default() |= recorded.contains(&g.appid);
    }
    for row in parsed.rows.iter_mut().filter(|r| r.hours.is_some() && by_name.get(&moth_core::data_io::name_key(&r.name)).copied().unwrap_or(false)) {
        parsed.skipped.push(moth_core::data_io::SkippedRow {
            line: row.line as u32,
            name: row.name.clone(),
            reason: moth_core::i18n::tr(crate::repo::language(conn), "This file's hours already include the time Moth recorded for this game, so they were not added again."),
        });
        row.hours = None;
    }
    Ok(())
}

fn import_csv_text_in(conn: &mut Connection, text: &str, today: &str, include_held_in_skipped: bool) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    let mut parsed = moth_core::data_io::read_import_table_in(crate::repo::language(conn), text)?;
    if parsed.hours_are_totals {
        drop_hours_already_recorded(conn, &mut parsed)?;
    }
    let rows_read = (parsed.rows.len() + parsed.skipped.iter().filter(|s| moth_core::data_io::name_key(&s.name).is_empty()).count()) as u32;
    let (summary, undo, held_skipped, held_rows) = import_rows_held(conn, &parsed.rows, today)?;
    if include_held_in_skipped {
        parsed.skipped.extend(held_skipped);
    }
    let mut conflicts = parsed.notes;
    conflicts.extend(summary.conflicts.iter().cloned());
    Ok((ImportSummary { rows_read, skipped: backup::cap_skipped(parsed.skipped), conflicts, ..summary }, undo, held_rows))
}

pub fn import_csv_text(conn: &mut Connection, text: &str, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    let (summary, undo, _) = import_csv_text_in(conn, text, today, true)?;
    Ok((summary, undo))
}

/// Rows another program's file gave, through the spreadsheet path: name match, `local:` games,
/// store hours kept, one undo. The file's own notes go to the report with the conflicts.
fn import_parsed_in(conn: &mut Connection, kind: ImportKind, parsed: moth_core::data_io::ParsedImport, today: &str, include_held_in_skipped: bool) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    let kept: HashSet<usize> = parsed.rows.iter().map(|r| r.line).filter(|&l| l > 0).collect();
    let rows_read = (parsed.rows.len() + parsed.skipped.iter().filter(|s| s.line == 0 || !kept.contains(&(s.line as usize))).count()) as u32;
    let (summary, undo, held_skipped, held_rows) = import_rows_held(conn, &parsed.rows, today)?;
    let mut skipped = parsed.skipped;
    if include_held_in_skipped {
        skipped.extend(held_skipped);
    }
    let mut conflicts = parsed.notes;
    conflicts.extend(summary.conflicts.iter().cloned());
    Ok((ImportSummary { kind: Some(kind), rows_read, skipped: backup::cap_skipped(skipped), conflicts, ..summary }, undo, held_rows))
}

pub fn import_text(conn: &mut Connection, kind: ImportKind, text: &str, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    import_named(conn, ImportFile { kind, lang: Lang::English, name: "", text }, today)
}

/// A file to import: what it is, the language its messages are worded in, its name and its text.
pub struct ImportFile<'a> {
    pub kind: ImportKind,
    pub lang: Lang,
    pub name: &'a str,
    pub text: &'a str,
}

fn import_named_in(conn: &mut Connection, file: ImportFile, today: &str, include_held_in_skipped: bool) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    let ImportFile { kind, lang, name, text } = file;
    match kind {
        ImportKind::Csv => import_csv_text_in(conn, text, today, include_held_in_skipped),
        ImportKind::Playnite => import_parsed_in(conn, kind, moth_core::playnite::parse_in(lang, text)?, today, include_held_in_skipped),
        ImportKind::Rawg => import_parsed_in(conn, kind, moth_core::library_import::rawg::parse(lang, name, text)?, today, include_held_in_skipped),
        ImportKind::InfiniteBacklog => import_parsed_in(conn, kind, moth_core::library_import::infinite_backlog::parse(lang, text)?, today, include_held_in_skipped),
        ImportKind::Bottles => import_parsed_in(conn, ImportKind::Bottles, moth_core::library_import::bottles::parse(lang, &crate::launcher_imports::single_bottles_file(text.to_string(), String::new()))?, today, include_held_in_skipped),
        ImportKind::Faugus => import_parsed_in(conn, kind, moth_core::library_import::faugus::parse(lang, text)?, today, include_held_in_skipped),
        ImportKind::MothJson => {
            let doc = backup::parse(text).map_err(|e| e.to_string())?;
            let (summary, undo) = crate::db::write_msg(conn, |conn| backup::restore(conn, &doc, today).map_err(|e| e.to_string()))?;
            Ok((summary, undo, Vec::new()))
        }
    }
}

pub fn import_named_with_held(conn: &mut Connection, file: ImportFile, today: &str) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    import_named_in(conn, file, today, false)
}

pub fn import_named(conn: &mut Connection, file: ImportFile, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    let (summary, undo, _) = import_named_in(conn, file, today, true)?;
    Ok((summary, undo))
}

/// Bottles' Library, bottles and play time as import rows.
pub fn import_bottles_with_held(conn: &mut Connection, lang: Lang, files: &BottlesFiles, today: &str) -> Result<(ImportSummary, UndoEntry, Vec<moth_core::data_io::HeldRow>), String> {
    import_parsed_in(conn, ImportKind::Bottles, moth_core::library_import::bottles::parse(lang, files)?, today, false)
}

pub fn import_bottles(conn: &mut Connection, lang: Lang, files: &BottlesFiles, today: &str) -> Result<(ImportSummary, UndoEntry), String> {
    let (summary, undo, _) = import_parsed_in(conn, ImportKind::Bottles, moth_core::library_import::bottles::parse(lang, files)?, today, true)?;
    Ok((summary, undo))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views;
    use moth_core::data_copy::{import_report, ReportGroupId};
    use crate::data_io::test_support::*;

    fn skipped(summary: &ImportSummary) -> Vec<String> {
        import_report(Lang::English, summary).groups.into_iter().filter(|g| g.id == ReportGroupId::Skipped).flat_map(|g| g.items).map(|i| format!("{}: {}", i.name, i.detail)).collect()
    }

    #[test]
    fn a_finished_status_in_a_file_is_finished_before_moth_and_never_overrides_a_set_date() {
        use super::*;
        let mut prefs = crate::prefs::Prefs::default();
        let mut wished = HashSet::new();
        apply_status(&mut prefs, &mut wished, "1", Some(ImportStatus::Finished), false, "2026-10-29");
        assert_eq!((prefs.completed["1"].as_str(), prefs.finished_before_moth.clone()), ("2026-10-29", vec!["1".to_string()]));
        prefs.completed.insert("2".into(), "2026-01-01".into());
        apply_status(&mut prefs, &mut wished, "2", Some(ImportStatus::Finished), false, "2026-10-29");
        assert_eq!(prefs.completed["2"], "2026-01-01");
        assert!(!prefs.finished_before_moth.contains(&"2".to_string()));
    }

    #[test]
    fn a_long_skipped_list_is_cut_to_the_conflict_cap() {
        let rows: Vec<_> = (0..45).map(|i| moth_core::data_io::SkippedRow { line: i, name: String::new(), reason: "x".into() }).collect();
        assert_eq!(backup::cap_skipped(rows).len(), 20);
    }

    #[test]
    fn csv_hours_become_pre_moth_hours_not_sessions_and_count_in_totals() {
        let mut conn = db();
        let csv = "Title,Hours,Status\nCeleste,12.5,Completed\nHades,3,Dropped\nWish,,Wishlist\n,4,\n";
        let (s, _) = import_csv_text(&mut conn, csv, today()).unwrap();
        assert_eq!((s.added_games, s.matched_existing, s.hours_imported, s.rows_read), (3, 0, 15.5, 4));
        assert_eq!(s.skipped.len(), 1);
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        let totals = played(&conn);
        assert_eq!((totals["local:celeste"], totals["local:hades"]), (12.5, 3.0));
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:celeste") && prefs.dropped.contains_key("local:hades") && prefs.wishlist == vec!["local:wish"]);
    }

    #[test]
    fn a_name_that_fits_two_local_games_is_held_asked_about_and_added_after_the_answer() {
        let mut conn = db();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Hades'), ('local:b', 'HADES')", []).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nHades,4\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games, s.hours_imported, s.skipped.len()), (0, 0, 0.0, 1));
        assert_eq!(crate::choice::questions::pending(&conn).unwrap().items.len(), 1);
        let answered = crate::choice::questions::answer(&conn, "csv_match:hades", "local:b", None).unwrap();
        crate::choice::apply::apply(&conn, &answered).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nHades,4\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.hours_imported), (1, 4.0));
        assert_eq!(played(&conn)["local:b"], 4.0);
        assert!(crate::choice::questions::pending(&conn).unwrap().items.is_empty());
    }

    #[test]
    fn inline_held_row_resolution_applies_immediately_with_undo_and_clears_inbox_question() {
        let mut conn = db();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Hades'), ('local:b', 'HADES')", []).unwrap();
        let (s, _, held) = import_csv_text_in(&mut conn, "Name,Hours\nHades,4\n", today(), false).unwrap();
        assert_eq!(s.held.len(), 1);
        assert!(s.skipped.is_empty());
        assert_eq!(s.held[0].candidates.len(), 2);
        assert_eq!(crate::choice::questions::pending(&conn).unwrap().items.len(), 1);

        let (applied, _, undo) = resolve_held_rows(&mut conn, &held, "local:b", Some("process:csv:hades"), today()).unwrap();
        assert!(applied);
        assert_eq!(played(&conn)["local:b"], 4.0);
        assert!(crate::choice::questions::pending(&conn).unwrap().items.is_empty());

        // Undo reverts the inline-applied hours and restores the pending choice question.
        crate::undo::apply(&mut conn, undo.unwrap()).unwrap();
        assert_eq!(played(&conn).get("local:b").copied().unwrap_or(0.0), 0.0);
        assert_eq!(crate::choice::questions::pending(&conn).unwrap().items.len(), 1);
    }

    #[test]
    fn a_reimport_replaces_the_number_instead_of_adding_it() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,5\n", today()).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nceleste,8\n", today()).unwrap();
        assert_eq!((s.added_games, s.matched_existing), (0, 1));
        assert_eq!(played(&conn)["local:celeste"], 8.0);
    }

    #[test]
    fn a_csv_past_the_game_cap_imports_the_first_ones_and_the_report_says_so() {
        let mut conn = db();
        let max = moth_core::playnite::MAX_GAMES;
        let csv = format!("Name,Hours\n{}", "Hades,2\n".repeat(max + 1));
        let (s, _) = import_csv_text(&mut conn, &csv, today()).unwrap();
        assert_eq!((s.rows_read, s.added_games, s.duplicates), (max as u32, 1, max as u32 - 1));
        assert_eq!(import_report(Lang::English, &s).conflicts, [format!("Moth imported the first {max} games; this file lists {}.", max + 1)]);
        let (full, _) = import_csv_text(&mut conn, &format!("Name,Hours\n{}", "Celeste,2\n".repeat(max)), today()).unwrap();
        assert_eq!((full.rows_read, full.added_games, full.duplicates), (max as u32, 1, max as u32 - 1));
        assert!(full.conflicts.is_empty(), "{:?}", full.conflicts);
    }

    #[test]
    fn the_report_counts_games_whose_earlier_imported_hours_were_replaced() {
        let mut conn = db();
        let (first, _) = import_csv_text(&mut conn, "Name,Hours\nCeleste,5\nHades,3\nTunic,2\n", today()).unwrap();
        assert_eq!(first.hours_replaced, 0, "nothing was imported before");
        let (s, _) = import_csv_text(&mut conn, "Name,Hours\nCeleste,8\nHades,3\nTunic,\nInscryption,4\n", today()).unwrap();
        assert_eq!((s.hours_replaced, s.matched_existing, s.added_games), (1, 3, 1), "only Celeste's hours changed");
        assert!(import_report(Lang::English, &s).note.starts_with("Hours you imported earlier for 1 game were replaced."));
        let (same, _) = import_csv_text(&mut conn, "Name,Hours\nCeleste,8\n", today()).unwrap();
        assert_eq!(same.hours_replaced, 0, "the same number again replaces nothing");
        assert!(import_report(Lang::English, &same).note.starts_with("Nothing you had was changed."));
    }

    #[test]
    fn only_the_current_store_accounts_games_are_matched() {
        let mut conn = db();
        let mut owned = std::collections::HashMap::new();
        owned.insert("570".to_string(), repo::OwnedGame { name: "Dota 2".into(), playtime_minutes: 600, installed: None });
        repo::replace_owned_games(&conn, "76561198999999999", &owned).unwrap();
        repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) SELECT uuid, 'steam', '76561198000000000' FROM profiles", []).unwrap();
        let names: Vec<String> = known_games(&conn).unwrap().into_iter().map(|g| g.name).collect();
        assert!(!names.contains(&"Dota 2".to_string()), "{names:?}");
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nDota 2,200\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games), (0, 1));
    }

    #[test]
    fn a_csv_row_matches_a_game_from_a_connected_itch_or_xbox_account() {
        let mut conn = db();
        for (account, appid, name, minutes) in [("itch:4242", "itch:1", "Celeste Classic", 0), ("xbox:2533", "xbox:1001", "Halo Infinite", 600), ("itch:other", "itch:2", "Unlinked Game", 0)] {
            let games = [(appid.to_string(), repo::OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None })].into();
            repo::replace_owned_games(&conn, account, &games).unwrap();
        }
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Itch, "4242").unwrap();
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        let known: Vec<(String, bool)> = known_games(&conn).unwrap().into_iter().map(|g| (g.appid, g.store_reports)).collect();
        assert!(known.contains(&("itch:1".to_string(), false)) && known.contains(&("xbox:1001".to_string(), true)), "{known:?}");
        assert!(!known.iter().any(|(a, _)| a == "itch:2"));
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nHalo Infinite,200\nCeleste Classic,3\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.added_games, s.hours_kept_from_store), (2, 0, 1));
    }

    #[test]
    fn a_gog_or_epic_only_library_is_known_to_the_import() {
        let conn = db();
        let games = [("gog:1".to_string(), repo::OwnedGame { name: "Witcher".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, repo::CLOUD_BUCKET, &games).unwrap();
        let known: Vec<String> = known_games(&conn).unwrap().into_iter().map(|g| g.appid).collect();
        assert!(known.contains(&"gog:1".to_string()), "{known:?}");
    }

    #[test]
    fn store_hours_win_over_imported_hours_for_a_reported_game() {
        let mut conn = db();
        let mut owned = std::collections::HashMap::new();
        owned.insert("570".to_string(), repo::OwnedGame { name: "Dota 2".into(), playtime_minutes: 600, installed: None });
        owned.insert("620".to_string(), repo::OwnedGame { name: "Portal 2".into(), playtime_minutes: 0, installed: None });
        repo::replace_owned_games(&conn, "76561198000000000", &owned).unwrap();
        repo::current_user(&conn).unwrap();
        conn.execute("INSERT INTO linked_accounts (uuid, platform, external_id) SELECT uuid, 'steam', '76561198000000000' FROM profiles", []).unwrap();
        let (s, _) = import_csv_text(&mut conn, "Game,Hours\nDota 2,200\nPortal 2,7\n", today()).unwrap();
        assert_eq!((s.matched_existing, s.hours_kept_from_store, s.hours_imported), (2, 1, 7.0));
        let totals = {
            let user = repo::current_user(&conn).unwrap();
            let prefs = repo::load_prefs(&conn, &user).unwrap();
            let dir = std::env::temp_dir().join(format!("moth-dataio-store-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let cards = views::compute_games(&conn, &dir, Some("76561198000000000"), &[], &prefs).unwrap();
            std::fs::remove_dir_all(&dir).ok();
            cards.into_iter().map(|c| (c.appid, c.played_hours)).collect::<std::collections::HashMap<_, _>>()
        };
        assert_eq!((totals["570"], totals["620"]), (10.0, 7.0));
    }

    #[test]
    fn undo_removes_the_whole_csv_import() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,5\n", today()).unwrap();
        let (_, undo) = import_csv_text(&mut conn, "Name,Hours,Status\nCeleste,9,Completed\nHades,3,\n", today()).unwrap();
        crate::undo::apply(&mut conn, undo).unwrap();
        let totals = played(&conn);
        assert_eq!(totals.len(), 1);
        assert_eq!(totals["local:celeste"], 5.0);
        let user = repo::current_user(&conn).unwrap();
        assert!(repo::load_prefs(&conn, &user).unwrap().completed.is_empty());
    }

    #[test]
    fn one_game_of_an_import_undoes_alone_and_the_whole_undo_takes_the_rest() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,5\n", today()).unwrap();
        let (s, undo) = import_csv_text(&mut conn, "Name,Hours,Status\nCeleste,9,Completed\nHades,3,\nTunic,,\n", today()).unwrap();
        let changes: Vec<_> = s.games.iter().map(|g| (g.appid.as_str(), g.change.clone())).collect();
        assert_eq!(changes, [("local:celeste", GameChange::Hours { hours: 9.0, before: Some(5.0) }), ("local:hades", GameChange::Added { hours: 3.0 }), ("local:tunic", GameChange::Added { hours: 0.0 })]);
        let store = crate::undo::UndoStore::default();
        let token = store.push(undo);
        let user = repo::current_user(&conn).unwrap();

        crate::undo::apply(&mut conn, store.take(&format!("{token}:local:celeste")).unwrap()).unwrap();
        let totals = played(&conn);
        assert_eq!((totals["local:celeste"], totals["local:hades"]), (5.0, 3.0), "Celeste's earlier hours are back, Hades stays");
        assert!(repo::load_prefs(&conn, &user).unwrap().completed.is_empty(), "the file's status for Celeste went with it");
        assert!(store.take(&format!("{token}:local:celeste")).is_none(), "one game undoes once");

        crate::undo::apply(&mut conn, store.take(&token).unwrap()).unwrap();
        let totals = played(&conn);
        assert_eq!((totals.len(), totals["local:celeste"]), (1, 5.0), "the rest went, Celeste untouched");
        assert!(store.take(&format!("{token}:local:hades")).is_none(), "after the whole undo no game is left to undo");
    }

    #[test]
    fn a_playnite_export_adds_games_hours_and_statuses_and_undoes_as_one() {
        let mut conn = db();
        let text = r#"[{"Name":"Hades","Playtime":7200,"CompletionStatus":"Completed"},{"Name":"Tunic","Playtime":3600,"CompletionStatus":"On Hold"}]"#;
        let (summary, undo) = import_text(&mut conn, ImportKind::Playnite, text, today()).unwrap();
        assert_eq!((summary.kind, summary.added_games, summary.hours_imported), (Some(ImportKind::Playnite), 2, 3.0));
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:hades"));
        assert!(prefs.set_aside.contains_key("local:tunic"));
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(played(&conn).is_empty());
        assert!(repo::load_prefs(&conn, &user).unwrap().set_aside.is_empty());
    }

    #[test]
    fn a_rawg_page_adds_games_with_statuses_matches_known_ones_and_notes_the_next_page() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nPortal 2,12\n", today()).unwrap();
        let text = r#"{"count": 90, "next": "https://rawg.io/api/users/mira/games?page=2", "results": [
            {"name": "Hades", "playtime": 30, "user_game": {"status": "beaten"}},
            {"name": "Portal 2", "user_game": {"status": "dropped"}},
            {"name": "Hollow Knight: Silksong", "user_game": {"status": "toplay"}}]}"#;
        let file = ImportFile { kind: ImportKind::Rawg, lang: Lang::English, name: "mira.json", text };
        let (summary, undo) = import_named(&mut conn, file, today()).unwrap();
        assert_eq!((summary.kind, summary.added_games, summary.matched_existing, summary.hours_imported), (Some(ImportKind::Rawg), 2, 1, 0.0));
        assert!(summary.conflicts[0].contains("page=2"), "{:?}", summary.conflicts);
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:hades") && prefs.dropped.contains_key("local:portal-2"));
        assert!(prefs.wishlist.iter().any(|a| a == "local:hollow-knight-silksong"));
        crate::undo::apply(&mut conn, undo).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.is_empty() && prefs.dropped.is_empty() && prefs.wishlist.is_empty());
    }

    #[test]
    fn an_infinite_backlog_export_adds_one_game_per_name_with_minutes_as_hours_and_endless() {
        let mut conn = db();
        let text = "Game name,Platform,Playtime,Completion\nHades,Windows PC,2730,Completed\nHades,Nintendo Switch,600,Completed\nDestiny 2,Windows PC,12000,Continuous\n";
        let file = ImportFile { kind: ImportKind::InfiniteBacklog, lang: Lang::English, name: "InfiniteBacklog_GameCollection_2025-12-20.csv", text };
        let (summary, undo) = import_named(&mut conn, file, today()).unwrap();
        assert_eq!((summary.kind, summary.rows_read, summary.added_games, summary.duplicates, summary.hours_imported), (Some(ImportKind::InfiniteBacklog), 3, 2, 1, 245.5));
        let user = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &user).unwrap();
        assert!(prefs.completed.contains_key("local:hades") && prefs.endless == ["local:destiny-2"]);
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(played(&conn).is_empty() && repo::load_prefs(&conn, &user).unwrap().endless.is_empty());
    }

    #[test]
    fn a_kept_row_with_a_note_about_its_hours_is_read_once() {
        let mut conn = db();
        let text = "Game name,Playtime\nHades,lots\n,5\nCeleste,60\n";
        let file = ImportFile { kind: ImportKind::InfiniteBacklog, lang: Lang::English, name: "c.csv", text };
        let (summary, _) = import_named(&mut conn, file, today()).unwrap();
        assert_eq!((summary.rows_read, summary.added_games, summary.skipped.len()), (3, 2, 2));
    }

    #[test]
    fn bottles_programs_come_in_with_bottles_play_time_and_launchers_are_skipped_by_name() {
        use moth_core::library_import::bottles::{BottleFile, PlayTotal};
        let mut conn = db();
        let bottle = "External_Programs:\n    a:\n        executable: Hades.exe\n        id: a\n        name: Hades\n    b:\n        executable: Battle.net.exe\n        id: b\n        name: Battle.net\nName: Games\n";
        let files = BottlesFiles { bottles: vec![BottleFile { folder: "Games".into(), text: bottle.into() }], play: vec![PlayTotal { bottle: "Games".into(), program: "Hades".into(), seconds: 5400.0 }], ..BottlesFiles::default() };
        let (summary, undo) = import_bottles(&mut conn, Lang::English, &files, today()).unwrap();
        assert_eq!((summary.kind, summary.added_games, summary.hours_imported), (Some(ImportKind::Bottles), 1, 1.5));
        assert_eq!(skipped(&summary), ["Battle.net: A launcher or installer, not a game."]);
        crate::undo::apply(&mut conn, undo).unwrap();
        assert!(played(&conn).is_empty());
    }

    #[test]
    fn a_bottle_too_large_to_read_is_one_report_line_and_the_other_bottles_import() {
        let base = std::env::temp_dir().join(format!("moth-bottles-report-{}", uuid::Uuid::new_v4()));
        for (folder, text) in [("Games", "External_Programs:\n    a:\n        id: a\n        name: Hades\nName: Games\n".to_string()), ("Huge", format!("Name: Huge\n#{}\n", "x".repeat(2 * 1024 * 1024)))] {
            std::fs::create_dir_all(base.join("bottles").join(folder)).unwrap();
            std::fs::write(base.join("bottles").join(folder).join("bottle.yml"), text).unwrap();
        }
        let files = crate::launcher_imports::read_bottles_folder(&base).unwrap();
        let mut conn = db();
        let (summary, _) = import_bottles(&mut conn, Lang::English, &files, today()).unwrap();
        assert_eq!(summary.added_games, 1);
        assert_eq!(skipped(&summary), ["Huge: This bottle's bottle.yml is too large to read."]);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn faugus_games_come_in_with_their_seconds_as_hours_and_a_known_name_is_matched() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nHades,10\n", today()).unwrap();
        let text = r#"[{"title":"Hades","path":"/g/Hades.exe","playtime":7200},{"title":"Tunic","path":"/g/Tunic.exe","playtime":5400},{"title":"EA app","path":"/p/drive_c/Program Files/Electronic Arts/EA Desktop/EA Desktop/EALauncher.exe"}]"#;
        let file = ImportFile { kind: ImportKind::Faugus, lang: Lang::English, name: "games.json", text };
        let (summary, undo) = import_named(&mut conn, file, today()).unwrap();
        assert_eq!((summary.kind, summary.added_games, summary.matched_existing, summary.hours_imported), (Some(ImportKind::Faugus), 1, 1, 3.5));
        assert_eq!(skipped(&summary), ["EA app: A launcher or installer, not a game."]);
        crate::undo::apply(&mut conn, undo).unwrap();
    }

    #[test]
    fn a_close_name_is_added_as_its_own_game_and_listed_as_maybe_the_same() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nThe Witcher 3: Wild Hunt,5\n", today()).unwrap();
        let text = r#"[{"Name":"Witcher 3 Wild Hunt GOTY Edition","Playtime":3600},{"Name":"Tunic"}]"#;
        let (summary, _) = import_text(&mut conn, ImportKind::Playnite, text, today()).unwrap();
        assert_eq!(summary.added_games, 2);
        let pairs: Vec<_> = summary.maybe_same.iter().map(|p| (p.new_appid.as_str(), p.existing_appid.as_str())).collect();
        assert_eq!(pairs, [("local:witcher-3-wild-hunt-goty-edition", "local:the-witcher-3-wild-hunt")]);
    }

    #[test]
    fn a_bad_file_is_a_readable_error() {
        let mut conn = db();
        assert!(import_csv_text(&mut conn, "Foo,Bar\n1,2\n", today()).err().unwrap().contains("Name, Title or Game"));
        assert!(import_text(&mut conn, ImportKind::MothJson, "{}", today()).err().unwrap().contains("not a Moth backup"));
    }

    #[test]
    fn an_older_library_file_adds_no_hours_to_a_game_with_recorded_sessions() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\nHades,6\n", today()).unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:celeste", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T22:00:00+02:00", minutes: 120.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let before = played(&conn);
        let old = "name,status,hours,store,estimate_hours\nCeleste,Playing,6.00,Local,\nHades,Playing,6.00,Local,\n";
        let (summary, _) = import_csv_text(&mut conn, old, today()).unwrap();
        assert_eq!(played(&conn), before, "Celeste kept its 4h + 2h, Hades its 6h");
        assert_eq!(summary.skipped.len(), 1);
        assert_eq!(summary.skipped[0].name, "Celeste");
    }

    #[test]
    fn a_sessions_export_is_refused_by_the_importer() {
        let mut conn = db();
        let err = import_csv_text(&mut conn, "date,start,utc_offset,game,store,device,hours\n2026-08-01,20:00:00,+02:00,Hades,Steam,PC,1.50\n", today()).err().unwrap();
        assert!(err.contains("Sessions"), "{err}");
    }
}
