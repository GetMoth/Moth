use std::path::PathBuf;
use std::time::Instant;

fn time<T>(label: &str, runs: usize, mut f: impl FnMut() -> T) {
    let _ = f();
    let mut ms: Vec<f64> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(f());
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    eprintln!("PERF {label:<28} median {:>8.2} ms  min {:>8.2} ms", ms[ms.len() / 2], ms[0]);
}

#[test]
#[ignore]
fn perf_views() {
    let Some(dir) = std::env::var_os("MOTH_PERF_DATA").map(PathBuf::from) else { return };
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let w = crate::library::World::load(&conn, &dir).unwrap();
    if std::env::var_os("MOTH_PERF_KEYCHAIN").is_some() {
        crate::secrets::enable_os_store();
    }
    let appid = w.cards[w.cards.len() / 2].appid.clone();
    let day = chrono::Local::now().date_naive();
    time("db::open", 20, || crate::db::open(&dir.join("moth.sqlite3")).unwrap());
    time("World::load", 10, || crate::library::World::load(&conn, &dir).unwrap());
    time("World::shared (warm)", 10, || crate::library::World::shared(&conn, &dir).unwrap());
    let cold = || crate::library::forget_shared();
    time("library cmd (cold)", 10, || {
        cold();
        crate::library::library_view(&crate::library::World::shared(&conn, &dir).unwrap())
    });
    time("library cmd (warm)", 10, || crate::library::library_view(&crate::library::World::shared(&conn, &dir).unwrap()));
    time("year::build_day (cold)", 10, || {
        cold();
        crate::year::build_day(&conn, &dir, day).unwrap()
    });
    let rows = crate::repo::load_sessions(&conn).unwrap();
    time("placement::load_rows", 10, || crate::placement::Loaded::load_rows(&conn, &rows, &chrono::Local, chrono::Utc::now()).unwrap());
    let loaded = crate::placement::Loaded::load_rows(&conn, &rows, &chrono::Local, chrono::Utc::now()).unwrap();
    time("loaded.pending", 10, || loaded.pending());
    time("pending_and_left_out_in", 10, || crate::placement::pending_and_left_out_in(&conn, &rows).unwrap());
    time("last_measured_reads", 10, || crate::placement::last_measured_reads(&conn).unwrap());
    time("library_view", 10, || crate::library::library_view(&w));
    time("card_view only", 10, || crate::library::card_view(&w, &appid));
    time("tonight::build_view", 10, || crate::tonight::build_view(&conn, &dir).unwrap());
    time("year::build_view", 10, || crate::year::build_view(&conn, &dir, Default::default()).unwrap());
    time("year::build_day", 10, || crate::year::build_day(&conn, &dir, day).unwrap());
    time("settings::build_view", 5, || crate::settings::build_view(&conn, &dir, &dir, moth_core::permission::PermissionState::Granted).unwrap());
    time("settings::connections", 5, || crate::settings::connections(&dir, &dir));
    time("arrivals::build_view", 10, || crate::arrivals::build_view(&conn).unwrap());
    time("itad wishes", 10, || crate::itad_commands::wishes(&conn, &dir).unwrap());
    time("released_dlc", 10, || crate::itad_commands::released_dlc(&conn, &dir).unwrap());
}
