use super::*;

/// What a store-hours alert asks for.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StoreCheckAction {
    Ignore,
    Fix,
}

fn local_span(day: &str, from: &str, minutes: f64) -> Result<(String, String), String> {
    span_from(day, from, minutes, crate::views::local_stamp)
}

fn span_from(day: &str, from: &str, minutes: f64, stamp: impl Fn(NaiveDateTime) -> Result<chrono::DateTime<chrono::FixedOffset>, String>) -> Result<(String, String), String> {
    let start = NaiveDateTime::parse_from_str(&format!("{day}T{from}:00"), "%Y-%m-%dT%H:%M:%S").map_err(|_| format!("not a day and time: {day} {from}"))?;
    let start = stamp(start)?;
    let end = start + Duration::seconds((minutes * 60.0).round() as i64);
    Ok((start.to_rfc3339(), end.to_rfc3339()))
}

/// A session added from the card or the Log a session dialog.
struct Logged<'a> {
    /// The card to answer with.
    card: &'a str,
    appid: &'a str,
    span: (String, String),
    minutes: f64,
    source: &'a str,
    device: &'a str,
    kind: &'a str,
}

fn add_session_change(state: &AppState, undo: &UndoStore, s: Logged, toast: impl FnOnce(&World) -> String) -> Change {
    let (mut conn, w) = load(state)?;
    let new = repo::NewSession { appid: s.appid, start: &s.span.0, end: &s.span.1, minutes: moth_core::numeric::round(s.minutes, 1), source: Some(s.source), edited: false, kind: s.kind, device: Some(s.device) };
    let id = repo::append_session_row(&conn, &new, None).map_err(err)?;
    crate::placement::reduce_placed_or_warn(&conn);
    respond(state, &mut conn, undo, UndoEntry::SessionsById { before: vec![], after_ids: vec![id] }, Some(s.card), toast(&w))
}

fn find_mismatch(w: &World, members: &[String], copy_appid: &str, store: &str, store_minutes: i64) -> Result<moth_core::recon::Mismatch, String> {
    library::store_mismatches(w, members)
        .into_iter()
        .find(|m| m.appid == copy_appid && m.store == store && (m.store_hours * 60.0).round() as i64 == store_minutes)
        .ok_or_else(|| moth_core::i18n::tr_with(w.lang(), "{} now reports different hours. Open the game again.", &[store]))
}

#[tauri::command]
pub async fn library_store_check(app: tauri::AppHandle, appid: String, copy_appid: String, store: String, store_minutes: i64, action: StoreCheckAction) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_store_check", move |app| library_store_check_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, copy_appid, store, store_minutes, action)).await
}

#[allow(clippy::too_many_arguments)]
pub fn library_store_check_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, appid: String, copy_appid: String, store: String, store_minutes: i64, action: StoreCheckAction) -> Change {
    wiping.check()?;
    let (conn, w) = load(&state)?;
    let members = w.members(&appid);
    let m = find_mismatch(&w, &members, &copy_appid, &store, store_minutes)?;
    match (action, m.diff_hours > 0.0) {
        (StoreCheckAction::Ignore, true) => change(&state, &undo, Some(&appid), |w, p| {
            library_ops::ignore_store_hours(p, &copy_appid, &store, store_minutes);
            Ok(toasts::store_hours_kept(w.lang(), &name_of(w, &appid)))
        }),
        (StoreCheckAction::Ignore, false) => change(&state, &undo, Some(&appid), |w, p| {
            library_ops::keep_moths_excess(p, &copy_appid, &store, -m.diff_hours);
            Ok(toasts::store_hours_kept(w.lang(), &name_of(w, &appid)))
        }),
        (StoreCheckAction::Fix, false) => Err(moth_core::i18n::tr(w.lang(), "Moth counted more than the store; there is nothing to add.")),
        (StoreCheckAction::Fix, true) => {
            if m.held {
                return Err(moth_core::i18n::tr(w.lang(), "Notifications already asks about these hours. Place them there."));
            }
            let minutes = m.diff_hours * 60.0;
            let end = crate::placement::store_read_end(&conn, &copy_appid, chrono::Local::now());
            let start = end - Duration::seconds((minutes * 60.0).round() as i64);
            let device = store_default_device(&store);
            let span = (start.to_rfc3339(), end.to_rfc3339());
            add_session_change(&state, &undo, Logged { card: &appid, appid: &copy_appid, span, minutes, source: "store-check", device, kind: repo::KIND_UNTRACKED }, |w| toasts::hours_fixed(w.lang(), &name_of(w, &appid), false))
        }
    }
}

/// The Log a session form as the dialog sends it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LogSession {
    pub appid: String,
    /// ISO day
    pub day: String,
    /// "20:14"
    pub from: String,
    pub minutes: f64,
    /// "Manual" or a store name.
    pub store: String,
    pub device: String,
    /// `manual` or `untracked`.
    pub kind: String,
    /// The pad form has no start-time field: a session that would end after now is moved back to end at now.
    #[serde(default)]
    pub ends_now: bool,
    /// How to handle an overlap with already-recorded play (`gaps`, `whole`, `none`), when the dialog already asked.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub overlap_choice: Option<String>,
    /// Optional scope (`game:{appid}` or `*`) to remember `overlap_choice` for future logs.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub overlap_remember: Option<String>,
    /// Question id returned by an overlap prompt (`log_overlap:{appid}#{start}#{end}`) so resubmitting freezes the exact span.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub overlap_id: Option<String>,
}

/// `span` moved earlier so it ends no later than `now`, keeping its length.
fn ending_by(span: (String, String), now: chrono::DateTime<chrono::FixedOffset>) -> Result<(String, String), String> {
    let (start, end) = (chrono::DateTime::parse_from_rfc3339(&span.0).map_err(err)?, chrono::DateTime::parse_from_rfc3339(&span.1).map_err(err)?);
    if end <= now {
        return Ok(span);
    }
    let start = now - (end - start);
    Ok((start.to_rfc3339(), now.to_rfc3339()))
}

fn frozen_overlap_span(entry: &LogSession, now: chrono::DateTime<chrono::FixedOffset>) -> Option<(String, String)> {
    let id = entry.overlap_id.as_deref()?;
    let prefix = format!("{}:{}#", moth_core::choices::ChoiceKind::LogOverlap.key(), entry.appid);
    let rest = id.strip_prefix(&prefix)?;
    let (start_s, end_s) = rest.split_once('#')?;
    let start = chrono::DateTime::parse_from_rfc3339(start_s).ok()?;
    let end = chrono::DateTime::parse_from_rfc3339(end_s).ok()?;
    let secs = (end - start).num_seconds();
    let expected = (entry.minutes * 60.0).round() as i64;
    if secs <= 0 || (secs - expected).abs() > 60 || end > now {
        return None;
    }
    Some((start_s.to_string(), end_s.to_string()))
}

const MIN_LOG_MINUTES: f64 = 5.0;
const MAX_LOG_MINUTES: f64 = 24.0 * 60.0;

fn validate_log(entry: &LogSession) -> Result<(), String> {
    if !(MIN_LOG_MINUTES..=MAX_LOG_MINUTES).contains(&entry.minutes) {
        return Err(format!("a session runs {MIN_LOG_MINUTES} minutes to 24 hours"));
    }
    if ![repo::KIND_MANUAL, repo::KIND_UNTRACKED].contains(&entry.kind.as_str()) {
        return Err(format!("a logged session is manual or untracked, not {}", entry.kind));
    }
    Ok(())
}

fn reject_future(end: &str, now: chrono::DateTime<chrono::FixedOffset>) -> Result<(), String> {
    let end = chrono::DateTime::parse_from_rfc3339(end).map_err(err)?;
    if end > now {
        return Err("a logged session can't end in the future".to_string());
    }
    Ok(())
}

fn validate_remember_scope<'a>(appid: &str, scope: Option<&'a str>) -> Result<Option<&'a str>, String> {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else { return Ok(None) };
    let allowed_game = moth_core::choices::game_scope(appid);
    if scope != moth_core::choices::ANY && scope != allowed_game {
        return Err(format!("invalid overlap remember scope: {scope}"));
    }
    Ok(Some(scope))
}

fn remember_overlap_scope(conn: &Connection, appid: &str, choice: &str, scope: Option<&str>) -> Result<(), String> {
    let Some(scope) = validate_remember_scope(appid, scope)? else { return Ok(()) };
    crate::choice::rules::remember(conn, moth_core::choices::ChoiceKind::LogOverlap, scope, choice).map_err(err)
}

fn no_write_change(w: &World, appid: &str, toast: String, overlap: Option<moth_core::choices::ChoiceQuestion>) -> LibraryChange {
    LibraryChange { library: library::library_view(w), card: library::card_view(w, appid), toast, undo: String::new(), overlap }
}

fn log_session_in(state: &AppState, undo: &UndoStore, entry: LogSession, now: chrono::DateTime<chrono::FixedOffset>) -> Change {
    validate_log(&entry)?;
    let explicit_choice = match entry.overlap_choice.as_deref() {
        Some(c) if [crate::choice::overlap::WHOLE, crate::choice::overlap::GAPS, crate::choice::overlap::NONE].contains(&c) => Some(c),
        Some(other) => return Err(format!("invalid overlap choice: {other}")),
        None => None,
    };
    let remember_scope = validate_remember_scope(&entry.appid, entry.overlap_remember.as_deref())?;
    crate::commands::ensure_game_known(&state.open()?, &entry.appid)?;
    let span = if explicit_choice.is_some() {
        if let Some(frozen) = frozen_overlap_span(&entry, now) {
            frozen
        } else {
            let mut s = local_span(&entry.day, &entry.from, entry.minutes)?;
            if entry.ends_now {
                s = ending_by(s, now)?;
            }
            s
        }
    } else {
        let mut s = local_span(&entry.day, &entry.from, entry.minutes)?;
        if entry.ends_now {
            s = ending_by(s, now)?;
        }
        s
    };
    reject_future(&span.1, now)?;
    let source = if entry.store == "Manual" { "manual" } else { entry.store.as_str() };
    let (mut conn, w) = load(state)?;
    if explicit_choice == Some(crate::choice::overlap::NONE) {
        remember_overlap_scope(&conn, &entry.appid, crate::choice::overlap::NONE, remember_scope)?;
        return Ok(no_write_change(&w, &entry.appid, moth_core::i18n::tr(w.lang(), "Nothing was added."), None));
    }
    let start_dt = chrono::DateTime::parse_from_rfc3339(&span.0).map_err(err)?;
    let end_dt = chrono::DateTime::parse_from_rfc3339(&span.1).map_err(err)?;
    let (start_utc, end_utc) = (start_dt.with_timezone(&chrono::Utc), end_dt.with_timezone(&chrono::Utc));
    let covered = crate::choice::overlap::overlaps_any(&conn, &w.members(&entry.appid), start_utc, end_utc).map_err(err)?;
    if covered.is_empty() {
        let id = crate::db::write_msg(&conn, |tx| {
            if let Some(choice) = explicit_choice {
                remember_overlap_scope(tx, &entry.appid, choice, remember_scope)?;
            }
            let new = repo::NewSession { appid: &entry.appid, start: &span.0, end: &span.1, minutes: moth_core::numeric::round(entry.minutes, 1), source: Some(source), edited: false, kind: &entry.kind, device: Some(&entry.device) };
            let id = repo::append_session_row(tx, &new, None).map_err(err)?;
            crate::placement::reduce_placed_or_warn(tx);
            Ok(id)
        })?;
        let toast = toasts::session_logged(w.lang(), &name_of(&w, &entry.appid), entry.minutes);
        return respond(state, &mut conn, undo, UndoEntry::SessionsById { before: vec![], after_ids: vec![id] }, Some(&entry.appid), toast);
    }
    let choice = match explicit_choice {
        Some(c) => Some(c.to_string()),
        None => crate::choice::overlap::rule(&conn, &entry.appid).map_err(err)?,
    };
    let Some(choice) = choice else {
        let free: i64 = moth_core::year_edit::uncovered(start_utc, end_utc, &covered).iter().map(|(a, b)| (*b - *a).num_seconds()).sum();
        let covered_minutes = ((end_utc - start_utc).num_seconds() - free) as f64 / 60.0;
        let id = format!("{}:{}#{}#{}", moth_core::choices::ChoiceKind::LogOverlap.key(), entry.appid, span.0, span.1);
        let question = moth_core::choice_words::overlap(w.lang(), &id, &entry.appid, &name_of(&w, &entry.appid), covered_minutes);
        return Ok(no_write_change(&w, &entry.appid, String::new(), Some(question)));
    };
    match choice.as_str() {
        crate::choice::overlap::WHOLE => {
            let id = crate::db::write_msg(&conn, |tx| {
                remember_overlap_scope(tx, &entry.appid, &choice, remember_scope)?;
                let new = repo::NewSession { appid: &entry.appid, start: &span.0, end: &span.1, minutes: moth_core::numeric::round(entry.minutes, 1), source: Some(source), edited: false, kind: &entry.kind, device: Some(&entry.device) };
                let id = repo::append_session_row(tx, &new, None).map_err(err)?;
                crate::placement::reduce_placed_or_warn(tx);
                Ok(id)
            })?;
            let toast = toasts::session_logged(w.lang(), &name_of(&w, &entry.appid), entry.minutes);
            respond(state, &mut conn, undo, UndoEntry::SessionsById { before: vec![], after_ids: vec![id] }, Some(&entry.appid), toast)
        }
        crate::choice::overlap::GAPS => {
            let offset = *start_dt.offset();
            let gaps: Vec<_> = moth_core::year_edit::uncovered(start_utc, end_utc, &covered).into_iter().filter(|(from, to)| (*to - *from).num_seconds() >= 60).collect();
            if gaps.is_empty() {
                remember_overlap_scope(&conn, &entry.appid, &choice, remember_scope)?;
                return Ok(no_write_change(&w, &entry.appid, moth_core::i18n::tr(w.lang(), "Nothing was added."), None));
            }
            let mut total_minutes = 0.0;
            let after_ids = crate::db::write_msg(&conn, |tx| {
                remember_overlap_scope(tx, &entry.appid, &choice, remember_scope)?;
                let mut ids = Vec::with_capacity(gaps.len());
                for (from, to) in &gaps {
                    let minutes = moth_core::numeric::round((*to - *from).num_seconds() as f64 / 60.0, 1);
                    total_minutes += minutes;
                    let s = from.with_timezone(&offset).to_rfc3339();
                    let e = to.with_timezone(&offset).to_rfc3339();
                    let new = repo::NewSession { appid: &entry.appid, start: &s, end: &e, minutes, source: Some(source), edited: false, kind: &entry.kind, device: Some(&entry.device) };
                    ids.push(repo::append_session_row(tx, &new, None).map_err(err)?);
                }
                crate::placement::reduce_placed_or_warn(tx);
                Ok(ids)
            })?;
            let toast = toasts::session_logged(w.lang(), &name_of(&w, &entry.appid), total_minutes);
            respond(state, &mut conn, undo, UndoEntry::SessionsById { before: vec![], after_ids }, Some(&entry.appid), toast)
        }
        _ => {
            remember_overlap_scope(&conn, &entry.appid, &choice, remember_scope)?;
            Ok(no_write_change(&w, &entry.appid, moth_core::i18n::tr(w.lang(), "Nothing was added."), None))
        }
    }
}

#[tauri::command]
pub async fn library_log_session(app: tauri::AppHandle, entry: LogSession) -> IpcResult<LibraryChange> {
    crate::writer::run(&app, "library_log_session", move |app| library_log_session_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), entry)).await
}

pub fn library_log_session_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<crate::wiping::Wiping>, entry: LogSession) -> Change {
    wiping.check()?;
    log_session_in(&state, &undo, entry, chrono::Local::now().fixed_offset())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_log() -> LogSession {
        LogSession { appid: "1".into(), day: "2026-10-14".into(), from: "20:00".into(), minutes: 60.0, store: "Manual".into(), device: "PC".into(), kind: "manual".into(), ends_now: false, overlap_id: None, overlap_choice: None, overlap_remember: None }
    }

    #[test]
    fn a_session_that_would_end_after_now_is_moved_back_to_end_at_now() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap();
        let now = at("2026-10-14T21:14:00+00:00");
        let (start, end) = super::ending_by(("2026-10-14T20:14:00+00:00".into(), "2026-10-14T22:14:00+00:00".into()), now).unwrap();
        assert_eq!((at(&start), at(&end)), (at("2026-10-14T19:14:00+00:00"), now));
        let kept = ("2026-10-14T19:00:00+00:00".to_string(), "2026-10-14T20:00:00+00:00".to_string());
        assert_eq!(super::ending_by(kept.clone(), now).unwrap(), kept);
    }

    #[test]
    fn a_logged_session_needs_a_sane_length_and_kind() {
        let ok = sample_log();
        assert!(validate_log(&ok).is_ok());
        assert!(validate_log(&LogSession { minutes: 2.0, ..ok.clone() }).is_err());
        assert!(validate_log(&LogSession { kind: "auto".into(), ..ok }).is_err());
    }

    #[test]
    fn spans_use_the_local_day_and_time() {
        let (start, end) = local_span("2026-10-14", "20:00", 90.0).unwrap();
        let (s, e) = (crate::dateutil::parse_dt(&start), crate::dateutil::parse_dt(&end));
        assert_eq!((e - s).num_minutes(), 90);
        assert!(local_span("nope", "20:00", 5.0).is_err());
    }

    fn eu_stamp(local: NaiveDateTime) -> Result<chrono::DateTime<chrono::FixedOffset>, String> {
        let offset = |hours: i32| chrono::FixedOffset::east_opt(hours * 3600).unwrap();
        let at = |m, d, h| chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, 0, 0).unwrap();
        moth_core::dateutil::resolve_local(local, |t| {
            let (spring, autumn) = (at(3, 29, 2), at(10, 25, 2));
            if *t >= spring && *t < spring + Duration::hours(1) {
                chrono::LocalResult::None
            } else if *t >= autumn && *t < autumn + Duration::hours(1) {
                chrono::LocalResult::Ambiguous(offset(2).from_local_datetime(t).unwrap(), offset(1).from_local_datetime(t).unwrap())
            } else if *t > spring && *t < autumn {
                offset(2).from_local_datetime(t)
            } else {
                offset(1).from_local_datetime(t)
            }
        })
    }

    #[test]
    fn a_session_logged_in_october_for_a_july_day_keeps_the_summer_offset() {
        let (start, end) = span_from("2026-07-10", "20:00", 60.0, eu_stamp).unwrap();
        assert_eq!((start.as_str(), end.as_str()), ("2026-07-10T20:00:00+02:00", "2026-07-10T21:00:00+02:00"));
        assert_eq!(span_from("2026-01-10", "20:00", 60.0, eu_stamp).unwrap().0, "2026-01-10T20:00:00+01:00");
    }

    #[test]
    fn logging_across_a_clock_change_is_deterministic() {
        assert_eq!(span_from("2026-10-25", "02:30", 60.0, eu_stamp).unwrap().0, "2026-10-25T02:30:00+02:00", "ambiguous: the earlier one");
        assert_eq!(span_from("2026-03-29", "02:30", 60.0, eu_stamp).unwrap().0, "2026-03-29T03:00:00+02:00", "missing: the next moment that exists");
        let (start, end) = span_from("2026-10-25", "02:30", 120.0, eu_stamp).unwrap();
        assert_eq!(end, "2026-10-25T04:30:00+02:00", "{start}: the same instant as 03:30 winter time");
    }

    #[test]
    fn a_logged_session_cannot_end_in_the_future() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-14T12:00:00+02:00").unwrap();
        assert!(reject_future("2026-10-14T11:59:59+02:00", now).is_ok());
        assert!(reject_future("2026-10-14T12:00:01+02:00", now).is_err());
        assert!(reject_future("garbage", now).is_err());
    }

    #[test]
    fn logging_over_recorded_play_asks_inline_and_applies_gaps_or_remembered_rule() {
        let (state, undo) = super::super::test_support::scratch_state(&[("local:hades", "Hades")]);
        let dir = state.data_dir.clone();
        let now = chrono::Local::now().fixed_offset();

        // First log: clean 19:00-20:00 yesterday (no overlap).
        let day = (now.date_naive() - Duration::days(1)).format("%Y-%m-%d").to_string();
        let first = LogSession { appid: "local:hades".into(), day: day.clone(), from: "19:00".into(), minutes: 60.0, ..sample_log() };
        let done = log_session_in(&state, &undo, first, now).unwrap();
        assert!(done.overlap.is_none());

        // Second log: 19:30-21:00 overlaps 30m -> returns inline question without writing or raising an inbox question.
        let second = LogSession { appid: "local:hades".into(), day: day.clone(), from: "19:30".into(), minutes: 90.0, ..sample_log() };
        let asked = log_session_in(&state, &undo, second.clone(), now).unwrap();
        let q = asked.overlap.expect("inline overlap question returned");
        assert_eq!(q.options.len(), 3);
        let conn = state.open().unwrap();
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);
        assert!(crate::choice::questions::pending(&conn).unwrap().items.is_empty());
        drop(conn);

        // Resubmit choosing gaps -> writes only the uncovered 60m gap, with undo.
        let gap_done = log_session_in(&state, &undo, LogSession { overlap_choice: Some("gaps".into()), ..second.clone() }, now).unwrap();
        assert!(gap_done.overlap.is_none());
        assert!(!gap_done.undo.is_empty());
        let conn = state.open().unwrap();
        let mins: Vec<f64> = repo::load_sessions(&conn).unwrap().into_iter().filter_map(|s| s.minutes).collect();
        assert_eq!(mins, [60.0, 60.0]);
        drop(conn);

        // Resubmit choosing none + remember for this game -> saves rule, adds nothing, and next overlapping log does not ask again.
        let none_done = log_session_in(&state, &undo, LogSession { overlap_choice: Some("none".into()), overlap_remember: Some("game:local:hades".into()), ..second.clone() }, now).unwrap();
        assert!(none_done.overlap.is_none());
        assert!(none_done.undo.is_empty());
        let auto_none = log_session_in(&state, &undo, second, now).unwrap();
        assert!(auto_none.overlap.is_none(), "saved rule applies without asking again");
        let conn = state.open().unwrap();
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
