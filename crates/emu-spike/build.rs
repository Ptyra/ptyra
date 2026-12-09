//! With the `ghostty` feature, compiles ghostty/shim.c and links libghostty-vt.
//! Without it, does nothing, so the workspace builds without Zig.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=ghostty/shim.c");
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_DIR");
    if env::var_os("CARGO_FEATURE_GHOSTTY").is_none() {
        return;
    }
    let dir = PathBuf::from(env::var("GHOSTTY_VT_DIR").expect("GHOSTTY_VT_DIR"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let object = out.join("shim.o");
    let ok = Command::new("cc")
        .args(["-O2", "-c", "-DGHOSTTY_STATIC", "-I"])
        .arg(dir.join("include"))
        .arg("ghostty/shim.c")
        .arg("-o")
        .arg(&object)
        .status()
        .expect("cc")
        .success();
    assert!(ok, "shim.c did not compile");
    let ok = Command::new("ar")
        .arg("crs")
        .arg(out.join("libshim.a"))
        .arg(&object)
        .status()
        .expect("ar")
        .success();
    assert!(ok, "ar failed");
    // OUT_DIR holds only archives. Next to the install's .dylib, macOS ld would
    // pick the dylib for `-lghostty-vt`, and the binary would not start.
    std::fs::copy(dir.join("lib/libghostty-vt.a"), out.join("libghostty-vt.a"))
        .expect("copy libghostty-vt.a");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=shim");
    println!("cargo:rustc-link-lib=static=ghostty-vt");
}
