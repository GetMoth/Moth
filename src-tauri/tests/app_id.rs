//! The app id is `app.getmoth.moth` everywhere it is spelled out: Tauri derives the data folder from
//! `tauri.conf.json`'s identifier, Android installs a different app under a different applicationId,
//! and the JNI symbols Rust exports must match the Kotlin package. A change to any of them is a
//! data-dir move and needs a migration, so it should fail here first.

use std::path::{Path, PathBuf};

const APP_ID: &str = "app.getmoth.moth";

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()))
}

/// The quoted value of the first `<key> = "..."` line in a Gradle Kotlin script.
fn gradle_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(key)?.trim_start().strip_prefix('=')?.trim();
        Some(rest.strip_prefix('"')?.strip_suffix('"')?.to_string())
    })
}

#[test]
fn tauri_conf_identifier_is_the_app_id() {
    let conf: serde_json::Value = serde_json::from_str(&read(&crate_dir().join("tauri.conf.json"))).expect("tauri.conf.json is JSON");
    assert_eq!(conf["identifier"].as_str(), Some(APP_ID));
}

#[test]
fn android_application_id_and_namespace_are_the_app_id() {
    let gradle = read(&crate_dir().join("gen/android/app/build.gradle.kts"));
    assert_eq!(gradle_value(&gradle, "applicationId").as_deref(), Some(APP_ID));
    assert_eq!(gradle_value(&gradle, "namespace").as_deref(), Some(APP_ID));
}

#[test]
fn kotlin_package_and_jni_symbols_match_the_app_id() {
    let kotlin_dir = crate_dir().join("gen/android/app/src/main/java").join(APP_ID.replace('.', "/"));
    let mut sources: Vec<PathBuf> = std::fs::read_dir(&kotlin_dir)
        .unwrap_or_else(|e| panic!("no Kotlin sources at {}: {e}", kotlin_dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "kt"))
        .collect();
    sources.sort();
    assert!(!sources.is_empty(), "no .kt files in {}", kotlin_dir.display());
    for source in &sources {
        assert_eq!(read(source).lines().next(), Some(format!("package {APP_ID}").as_str()), "{}", source.display());
    }

    let native = read(&kotlin_dir.join("MothNative.kt"));
    let externals: Vec<&str> = native.lines().filter_map(|l| l.split("external fun ").nth(1)?.split('(').next()).collect();
    assert!(!externals.is_empty(), "MothNative.kt declares no external fun");
    let rust = read(&crate_dir().join("src/android_background.rs"));
    let prefix = format!("Java_{}_MothNative_", APP_ID.replace('.', "_"));
    for name in &externals {
        assert!(rust.contains(&format!("fn {prefix}{name}<")), "android_background.rs has no {prefix}{name}");
    }
    assert_eq!(rust.matches("fn Java_").count(), externals.len(), "a JNI function in android_background.rs has no external fun");

    let bridge = read(&crate_dir().join("src/android_bridge.rs"));
    assert!(bridge.contains(&format!("register_android_plugin(\"{APP_ID}\", \"MothPlugin\")")));
}

/// The text between the first `(` after `from` and its matching `)`, split at top-level commas.
fn arguments_after<'a>(text: &'a str, from: &str) -> Vec<&'a str> {
    let start = text.find(from).unwrap_or_else(|| panic!("no {from}")) + from.len();
    let open = start + text[start..].find('(').expect("an argument list");
    let close = open + text[open..].find(')').expect("a closing parenthesis");
    text[open + 1..close].split(',').map(str::trim).filter(|a| !a.is_empty()).collect()
}

#[test]
fn each_external_fun_takes_the_jni_types_its_export_reads_in_the_same_order() {
    let kotlin_dir = crate_dir().join("gen/android/app/src/main/java").join(APP_ID.replace('.', "/"));
    let native = read(&kotlin_dir.join("MothNative.kt"));
    let rust = read(&crate_dir().join("src/android_background.rs"));
    let prefix = format!("Java_{}_MothNative_", APP_ID.replace('.', "_"));
    // What each Kotlin type arrives as on the Rust side of a static JNI call.
    let jni_of = |kotlin: &str| match kotlin {
        "String" => "JString",
        "Long" => "jlong",
        "Boolean" => "jboolean",
        "Int" => "jint",
        _ => "JObject",
    };
    let names: Vec<&str> = native.lines().filter_map(|l| l.split("external fun ").nth(1)?.split('(').next()).collect();
    assert!(!names.is_empty());
    for name in names {
        let kotlin: Vec<&str> = arguments_after(&native, &format!("external fun {name}")).iter().map(|a| a.rsplit(':').next().unwrap().trim()).collect();
        let exported: Vec<String> = arguments_after(&rust, &format!("fn {prefix}{name}<'local>"))
            .iter()
            .skip(2)
            .map(|a| a.rsplit(':').next().unwrap().trim().replace("<'local>", ""))
            .collect();
        let expected: Vec<&str> = kotlin.iter().map(|k| jni_of(k)).collect();
        assert_eq!(exported, expected, "{name}: Kotlin passes {kotlin:?}");
    }
}

#[test]
fn proguard_keeps_the_classes_rust_reaches_under_the_app_id() {
    let rules = read(&crate_dir().join("gen/android/app/proguard-rules.pro"));
    for class in ["MothKeystore", "MothNative"] {
        assert!(rules.lines().any(|l| l.trim_start().starts_with('-') && l.contains(&format!(" {APP_ID}.{class} "))), "proguard-rules.pro does not keep {APP_ID}.{class}");
    }
}
