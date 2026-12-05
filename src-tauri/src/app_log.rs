use std::path::Path;

use moth_core::diag_log::{self as dl, LineContext};

const FILE_NAME: &str = "moth";
const MAX_FILE_BYTES: u128 = 1024 * 1024;
const KEPT_FILES: usize = 3;
const QUIET_MODULES: [&str; 6] = ["hyper", "hyper_util", "reqwest", "rustls", "tao", "wry"];

const OWN_TARGET: &str = "moth_lib";

/// Info and above always; debug only from Moth's own modules while testing tools or a test label are on.
fn wanted(level: log::Level, target: &str) -> bool {
    level <= log::Level::Info || (crate::diag::debug_on() && target.starts_with(OWN_TARGET))
}

/// One log line with the ids and the home folder, tokens, e-mail addresses and URL query strings taken out.
pub fn format_line(now: &str, level: &str, target: &str, ctx: &LineContext, message: &str, home: Option<&str>) -> String {
    dl::format_line(now, level, target, ctx, message, home)
}

/// Installs the file logger under `logs_dir`, in release and debug builds alike.
pub fn install(app: &tauri::AppHandle, logs_dir: &Path) -> tauri::Result<()> {
    use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind};
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok().filter(|h| !h.is_empty());
    let mut builder = Builder::new()
        .level(log::LevelFilter::Debug)
        .filter(|meta| wanted(meta.level(), meta.target()))
        .max_file_size(MAX_FILE_BYTES)
        .rotation_strategy(RotationStrategy::KeepSome(KEPT_FILES))
        .clear_targets()
        .target(Target::new(TargetKind::Folder { path: logs_dir.to_path_buf(), file_name: Some(FILE_NAME.into()) }))
        .format(move |out, message, record| {
            let now = dl::timestamp(chrono::Utc::now().timestamp_millis());
            out.finish(format_args!("{}", format_line(&now, record.level().as_str(), record.target(), &crate::diag::context(), &message.to_string(), home.as_deref())));
        });
    for module in QUIET_MODULES {
        builder = builder.level_for(module, log::LevelFilter::Warn);
    }
    if cfg!(debug_assertions) {
        builder = builder.target(Target::new(TargetKind::Stdout));
    }
    app.plugin(builder.build())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> LineContext {
        LineContext { run: "r1".into(), ..Default::default() }
    }

    #[test]
    fn tokens_and_url_queries_never_reach_the_file() {
        let token = "abcDEF0123456789abcDEF0123456789abcDEF";
        let line = format_line("t", "WARN", "moth::x", &ctx(), &format!("fetch https://api.example.com/x?key=SECRET failed, token {token}"), None);
        assert!(!line.contains("SECRET"), "{line}");
        assert!(!line.contains(token), "{line}");
        assert!(line.starts_with("t WARN [moth::x] run=r1 "));
    }

    #[test]
    fn the_home_folder_is_shortened() {
        let line = format_line("t", "INFO", "m", &ctx(), "opened /home/ann/.local/share/moth/x", Some("/home/ann"));
        assert!(!line.contains("/home/ann"), "{line}");
    }

    #[test]
    fn debug_lines_need_the_switch_and_only_come_from_moth() {
        let _guard = crate::diag::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("moth-applog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::diag::init(&dir);
        assert!(wanted(log::Level::Info, "zbus") && wanted(log::Level::Warn, "moth_lib::db"));
        assert!(!wanted(log::Level::Debug, "moth_lib::db"));
        crate::diag::set_developer(&dir, moth_core::i18n::Lang::English, true);
        assert!(wanted(log::Level::Debug, "moth_lib::db") && !wanted(log::Level::Debug, "zbus"));
        crate::diag::set_developer(&dir, moth_core::i18n::Lang::English, false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
