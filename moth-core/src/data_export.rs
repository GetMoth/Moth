//! Export files as text: the Sessions CSV and the Library CSV, and the default file names.
//! The Full backup is a JSON document src-tauri builds from the database.

use chrono::TimeZone;

use crate::csv_text::{line, plain_field, text_field};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ExportKind {
    Backup,
    Sessions,
    Library,
}

impl ExportKind {
    pub fn file_name(self, today: &str) -> String {
        match self {
            ExportKind::Backup => format!("moth-backup-{today}.json"),
            ExportKind::Sessions => format!("moth-sessions-{today}.csv"),
            ExportKind::Library => format!("moth-library-{today}.csv"),
        }
    }

    pub fn filter_name(self) -> &'static str {
        match self {
            ExportKind::Backup => crate::i18n::i18n_key("Moth backup (JSON)"),
            ExportKind::Sessions | ExportKind::Library => crate::i18n::i18n_key("Spreadsheet (CSV)"),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::Backup => "json",
            ExportKind::Sessions | ExportKind::Library => "csv",
        }
    }
}

/// A stored start such as `2026-08-03T21:14:05+00:00` as the person's own date, time of day and
/// UTC offset in `tz`. The watcher stores UTC, so the stored text alone is not the local day.
pub fn local_start<Tz: TimeZone>(start: &str, tz: &Tz) -> (String, String, String) {
    match crate::dateutil::try_parse_dt(start) {
        Some(at) => {
            let local = at.with_timezone(tz).fixed_offset();
            (local.format("%Y-%m-%d").to_string(), local.format("%H:%M:%S").to_string(), local.format("%:z").to_string())
        }
        None => (start.to_string(), String::new(), String::new()),
    }
}

pub struct SessionCsvRow {
    pub start: String,
    pub game: String,
    pub store: String,
    pub device: String,
    pub minutes: f64,
}

fn hours_text(hours: f64) -> String {
    format!("{:.2}", hours)
}

/// One row per session, with `date`, `start` and `utc_offset` in `tz` (the person's own clock).
pub fn sessions_csv<Tz: TimeZone>(rows: &[SessionCsvRow], tz: &Tz) -> String {
    let mut out = line(&["date", "start", "utc_offset", "game", "store", "device", "hours"].map(String::from));
    for r in rows {
        let (date, time, offset) = local_start(&r.start, tz);
        out.push_str(&line(&[text_field(&date), text_field(&time), plain_field(&offset), text_field(&r.game), text_field(&r.store), text_field(&r.device), hours_text(r.minutes / 60.0)]));
    }
    out
}

pub struct LibraryCsvRow {
    pub name: String,
    pub status: String,
    /// What the game's total is now, everything counted.
    pub hours: f64,
    /// Hours of Moth's own recorded sessions inside `hours`.
    pub recorded_hours: f64,
    /// Hours added by hand (the fix-hours stepper), inside `hours` and kept in Moth, not in a file.
    pub adjusted_hours: f64,
    pub store: String,
    pub estimate_hours: Option<f64>,
}

impl LibraryCsvRow {
    /// What came from before Moth: the total less what Moth recorded and what was adjusted by hand.
    /// This is the one number an import reads back, so a round trip changes nothing.
    pub fn hours_before_moth(&self) -> f64 {
        (self.hours - self.recorded_hours - self.adjusted_hours).max(0.0)
    }
}

pub fn library_csv(rows: &[LibraryCsvRow]) -> String {
    let mut out = line(&["name", "status", "hours", "hours_recorded", "hours_before_moth", "store", "estimate_hours"].map(String::from));
    for r in rows {
        let estimate = r.estimate_hours.map(hours_text).unwrap_or_default();
        out.push_str(&line(&[text_field(&r.name), text_field(&r.status), hours_text(r.hours), hours_text(r.recorded_hours), hours_text(r.hours_before_moth()), text_field(&r.store), estimate]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_names_carry_the_date_and_kind() {
        assert_eq!(ExportKind::Backup.file_name("2026-10-14"), "moth-backup-2026-10-14.json");
        assert_eq!(ExportKind::Sessions.file_name("2026-10-14"), "moth-sessions-2026-10-14.csv");
        assert_eq!(ExportKind::Library.file_name("2026-10-14"), "moth-library-2026-10-14.csv");
    }

    fn utc_minus_5() -> chrono::FixedOffset {
        chrono::FixedOffset::west_opt(5 * 3600).unwrap()
    }

    fn row(start: &str) -> SessionCsvRow {
        SessionCsvRow { start: start.into(), game: "G".into(), store: "S".into(), device: "D".into(), minutes: 60.0 }
    }

    #[test]
    fn a_tampered_start_cannot_become_a_formula_in_the_date_or_time_columns() {
        let csv = sessions_csv(&[row("=cmd|calc!A0")], &chrono::Utc);
        assert!(csv.lines().nth(1).unwrap().starts_with("'=cmd|calc!A0,,,"), "{csv}");
    }

    #[test]
    fn starts_are_the_persons_local_date_time_and_offset() {
        let utc_late = "2026-10-17T02:30:00+00:00";
        assert_eq!(local_start(utc_late, &utc_minus_5()), ("2026-10-16".into(), "21:30:00".into(), "-05:00".into()));
        assert_eq!(local_start("2026-08-03T21:14:05+02:00", &chrono::Utc), ("2026-08-03".into(), "19:14:05".into(), "+00:00".into()));
        assert_eq!(local_start("2026-08-03", &chrono::Utc), ("2026-08-03".into(), String::new(), String::new()));
        assert_eq!(local_start("odd", &chrono::Utc), ("odd".into(), String::new(), String::new()));
    }

    #[test]
    fn sessions_csv_has_the_documented_columns_and_guards_names() {
        let rows = vec![
            SessionCsvRow { start: "2026-08-03T19:14:05+00:00".into(), game: "=cmd|' /C calc'!A0".into(), store: "Steam".into(), device: "PC".into(), minutes: 90.0 },
            SessionCsvRow { start: "2026-08-04T08:00:00+00:00".into(), game: "Hades, \"II\"".into(), store: "GOG".into(), device: "Steam Deck".into(), minutes: 30.0 },
        ];
        let csv = sessions_csv(&rows, &chrono::FixedOffset::east_opt(2 * 3600).unwrap());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "date,start,utc_offset,game,store,device,hours");
        assert_eq!(lines[1], "2026-08-03,21:14:05,+02:00,'=cmd|' /C calc'!A0,Steam,PC,1.50");
        assert_eq!(lines[2], "2026-08-04,10:00:00,+02:00,\"Hades, \"\"II\"\"\",GOG,Steam Deck,0.50");
    }

    #[test]
    fn a_late_evening_session_west_of_utc_keeps_its_local_day() {
        let csv = sessions_csv(&[row("2026-10-17T02:30:00+00:00")], &utc_minus_5());
        assert_eq!(csv.lines().nth(1).unwrap(), "2026-10-16,21:30:00,-05:00,G,S,D,1.00");
    }

    fn lib_row(hours: f64, recorded: f64, adjusted: f64) -> LibraryCsvRow {
        LibraryCsvRow { name: "Celeste".into(), status: "Playing".into(), hours, recorded_hours: recorded, adjusted_hours: adjusted, store: "Local".into(), estimate_hours: None }
    }

    #[test]
    fn library_csv_separates_recorded_hours_from_hours_before_moth() {
        let csv = library_csv(&[
            LibraryCsvRow { name: "Celeste".into(), status: "Finished".into(), hours: 12.34, recorded_hours: 2.34, adjusted_hours: 0.0, store: "Steam".into(), estimate_hours: Some(8.0) },
            LibraryCsvRow { name: "-Odd".into(), status: "Never played".into(), ..lib_row(0.0, 0.0, 0.0) },
        ]);
        assert_eq!(csv, "name,status,hours,hours_recorded,hours_before_moth,store,estimate_hours\nCeleste,Finished,12.34,2.34,10.00,Steam,8.00\n'-Odd,Never played,0.00,0.00,0.00,Local,\n");
    }

    #[test]
    fn exporting_then_importing_a_library_is_idempotent() {
        use crate::data_io::read_import_table;
        for (total, recorded, adjusted, before) in [(10.0, 10.0, 0.0, 0.0), (20.0, 10.0, 0.0, 10.0), (12.5, 2.0, 0.5, 10.0), (3.0, 5.0, 0.0, 0.0)] {
            let csv = library_csv(&[lib_row(total, recorded, adjusted)]);
            let parsed = read_import_table(&csv).unwrap();
            assert!(!parsed.hours_are_totals, "{csv}");
            assert_eq!(parsed.rows[0].hours, Some(before), "total {total}, recorded {recorded}, adjusted {adjusted}");
        }
    }

    #[test]
    fn a_sessions_export_cannot_be_imported_as_hours() {
        let csv = sessions_csv(&[row("2026-08-03T21:14:05+00:00")], &chrono::Utc);
        assert!(crate::data_io::read_import_table(&csv).unwrap_err().contains("Sessions"));
    }
}
