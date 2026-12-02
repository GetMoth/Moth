fn main() {
  for k in ["MOTH_BUILD_COMMIT", "MOTH_BUILD_DIRTY", "MOTH_BUILD_TIME"] {
    println!("cargo:rerun-if-env-changed={k}");
  }
  let windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") && std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc");
  if !windows_msvc {
    return tauri_build::build();
  }
  let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("windows-app-manifest.xml");
  println!("cargo:rerun-if-changed={}", manifest.display());
  println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
  println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
  tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest())).expect("tauri build");
}
