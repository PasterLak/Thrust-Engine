use std::env::var;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if var("CARGO_FEATURE_DLSS").is_err() || var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let features = var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    let library = if features.split(',').any(|feature| feature == "crt-static") {
        "nvsdk_ngx_s"
    } else {
        "nvsdk_ngx_d"
    };
    println!("cargo:rustc-link-search=native={root}/../../third_party/sdk/dlss/lib");
    println!("cargo:rustc-link-lib=static:-bundle={library}");
    for system in ["user32", "advapi32", "shell32", "shlwapi", "setupapi"] {
        println!("cargo:rustc-link-lib={system}");
    }
}
