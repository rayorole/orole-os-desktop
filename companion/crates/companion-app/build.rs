//! gpui-fast leaves the Windows manifest to the app. Without it the program cannot start.
//! The version of the service built from this checkout tells which running service is older.
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{dir}\\app.manifest");
    }
    let manifest = std::path::Path::new(&dir).join("../../../mygo.json");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(manifest).unwrap_or_default();
    println!("cargo:rustc-env=COMPANION_SERVICE_VERSION={}", version(&text));
}

/// The text after `"version":`, without a JSON parser.
fn version(json: &str) -> &str {
    let Some((_, after)) = json.split_once("\"version\"") else { return "" };
    let after = after.trim_start().trim_start_matches(':').trim_start();
    after.strip_prefix('"').and_then(|rest| rest.split_once('"')).map_or("", |(version, _)| version)
}
