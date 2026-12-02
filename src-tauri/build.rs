fn main() {
  for k in ["MOTH_BUILD_COMMIT", "MOTH_BUILD_DIRTY", "MOTH_BUILD_TIME"] {
    println!("cargo:rerun-if-env-changed={k}");
  }
  tauri_build::build()
}
