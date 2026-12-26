//! Links the JavaScriptCore that the system already provides.

fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS").expect("Cargo sets the target");

    match target.as_str() {
        "macos" => println!("cargo:rustc-link-lib=framework=JavaScriptCore"),
        _ => {
            pkg_config::probe_library("javascriptcoregtk-4.1")
                .or_else(|_| pkg_config::probe_library("javascriptcoregtk-6.0"))
                .expect(
                    "JavaScriptCore is missing: try `apt install libjavascriptcoregtk-4.1-dev`",
                );
        }
    }
}
