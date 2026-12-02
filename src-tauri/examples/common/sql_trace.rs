//! Counts every statement a closure runs on one connection (SQLite's profile trace) and prints how
//! often each ran, its total time and its query plan. For the benches only.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::sync::Mutex;

use anyhow::Result;
use rusqlite::{ffi, Connection};

static SEEN: Mutex<Option<HashMap<String, (u64, u64)>>> = Mutex::new(None);

unsafe extern "C" fn on_profile(kind: c_uint, _ctx: *mut c_void, stmt: *mut c_void, nanos: *mut c_void) -> c_int {
    if kind == ffi::SQLITE_TRACE_PROFILE {
        let text = unsafe { ffi::sqlite3_sql(stmt as *mut ffi::sqlite3_stmt) as *const c_char };
        if !text.is_null() {
            let sql = unsafe { CStr::from_ptr(text) }.to_string_lossy().split_whitespace().collect::<Vec<_>>().join(" ");
            let ns = unsafe { *(nanos as *const i64) } as u64;
            let mut seen = SEEN.lock().unwrap();
            let entry = seen.get_or_insert_with(HashMap::new).entry(sql).or_default();
            entry.0 += 1;
            entry.1 += ns;
        }
    }
    0
}

fn traced(conn: &Connection, run: &dyn Fn() -> Result<()>) -> Result<Vec<(String, u64, u64)>> {
    *SEEN.lock().unwrap() = Some(HashMap::new());
    unsafe { ffi::sqlite3_trace_v2(conn.handle(), ffi::SQLITE_TRACE_PROFILE, Some(on_profile), std::ptr::null_mut()) };
    let outcome = run();
    unsafe { ffi::sqlite3_trace_v2(conn.handle(), 0, None, std::ptr::null_mut()) };
    outcome?;
    let mut rows: Vec<(String, u64, u64)> = SEEN.lock().unwrap().take().unwrap_or_default().into_iter().map(|(sql, (n, ns))| (sql, n, ns)).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.2));
    Ok(rows)
}

fn plan(conn: &Connection, sql: &str) -> String {
    let Ok(mut stmt) = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")) else { return "(no plan)".into() };
    let mut rows = stmt.raw_query();
    let mut lines = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        lines.push(row.get::<_, String>(3).unwrap_or_default());
    }
    lines.join(" | ")
}

pub fn report(conn: &Connection, views: &[(&str, &dyn Fn() -> Result<()>)]) -> Result<()> {
    for (name, run) in views {
        let rows = traced(conn, *run)?;
        let (count, ns): (u64, u64) = rows.iter().fold((0, 0), |(c, t), r| (c + r.1, t + r.2));
        println!("== {name}: {count} statements, {:.2} ms in SQLite", ns as f64 / 1e6);
        for (sql, n, ns) in rows.iter().take(25) {
            let short: String = sql.chars().take(160).collect();
            println!("  {n:>6}x {:>8.3} ms  {short}", *ns as f64 / 1e6);
            println!("           plan: {}", plan(conn, sql));
        }
    }
    Ok(())
}
