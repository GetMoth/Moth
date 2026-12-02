use std::process::Command;

/// The variables the installed wrapper replaces or clears for Moth's own WebKit/GTK (flake.nix `isolation`),
/// plus the ones the GTK wrapper prefixes. The wrapper saves each as `MOTH_OUTER_<NAME>` first.
const VARS: &[&str] = &[
    "LD_LIBRARY_PATH", "__EGL_VENDOR_LIBRARY_DIRS", "__EGL_VENDOR_LIBRARY_FILENAMES", "LIBGL_DRIVERS_PATH",
    "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0",
    "GST_PLUGIN_SCANNER", "GST_PLUGIN_SCANNER_1_0", "GST_REGISTRY", "GST_REGISTRY_1_0", "GST_REGISTRY_FORK",
    "GIO_EXTRA_MODULES", "GIO_MODULE_DIR", "GDK_PIXBUF_MODULEDIR", "GDK_PIXBUF_MODULE_FILE",
    "GTK_PATH", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GTK_IM_MODULE_FILE", "GSETTINGS_SCHEMA_DIR",
    "GI_TYPELIB_PATH", "XDG_DATA_DIRS",
];

/// Gives a child the environment Moth was started with, not the library paths made for Moth's own webview:
/// Lutris, Heroic, umu and games break when they load Moth's GTK.
pub fn restore(cmd: &mut Command) -> &mut Command {
    restore_from(cmd, |name| std::env::var_os(name))
}

fn restore_from(cmd: &mut Command, get: impl Fn(&str) -> Option<std::ffi::OsString>) -> &mut Command {
    for name in VARS {
        match get(&format!("MOTH_OUTER_{name}")) {
            Some(v) if !v.is_empty() => cmd.env(name, v),
            Some(_) => cmd.env_remove(name),
            None => &mut *cmd,
        };
    }
    cmd
}

#[cfg(test)]
thread_local! {
    pub static OPENED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub fn open_url(url: &str) -> Result<(), String> {
    OPENED.with(|opened| opened.borrow_mut().push(url.to_string()));
    Ok(())
}

/// Opens a URL in the person's own environment: the desktop's handler (`xdg-open` on Linux), or the phone's browser on Android.
#[cfg(not(test))]
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("MOTH_OUTER_LD_LIBRARY_PATH").is_some() {
        let mut cmd = Command::new("xdg-open");
        restore(&mut cmd).arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(());
    }
    #[cfg(target_os = "android")]
    return crate::android_bridge::open_url(url).map_err(|e| e.to_string());
    #[cfg(not(target_os = "android"))]
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_sets_saved_values_and_clears_empty_ones() {
        let saved = |name: &str| match name {
            "MOTH_OUTER_GTK_PATH" => Some("/outer/gtk".into()),
            "MOTH_OUTER_GI_TYPELIB_PATH" => Some("".into()),
            _ => None,
        };
        let mut cmd = Command::new("true");
        restore_from(&mut cmd, saved);
        let envs: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        assert_eq!(envs[std::ffi::OsStr::new("GTK_PATH")], Some(std::ffi::OsStr::new("/outer/gtk")));
        assert_eq!(envs[std::ffi::OsStr::new("GI_TYPELIB_PATH")], None);
        assert!(!envs.contains_key(std::ffi::OsStr::new("GTK_EXE_PREFIX")));
    }
}
