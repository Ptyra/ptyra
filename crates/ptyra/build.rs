//! Links the emulator (M33): ghostty/shim.c over libghostty-vt.
//! The library comes from scripts/libghostty-vt.sh, or from $GHOSTTY_VT_DIR.
//! This script never downloads or builds the library itself.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=ghostty/shim.c");
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_DIR");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dir = env::var_os("GHOSTTY_VT_DIR").map_or_else(
        || manifest.join("../../vendor/libghostty-vt/install"),
        PathBuf::from,
    );
    let library = dir.join("lib/libghostty-vt.a");
    println!("cargo:rerun-if-changed={}", library.display());
    if !library.exists() {
        panic!(
            "\n\nlibghostty-vt is not built: {} is missing.\nRun scripts/libghostty-vt.sh once, or set GHOSTTY_VT_DIR to an install prefix.\n",
            library.display()
        );
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let object = out.join("shim.o");
    let ok = Command::new("cc")
        .args(["-O2", "-Wall", "-c", "-DGHOSTTY_STATIC", "-I"])
        .arg(dir.join("include"))
        .arg("ghostty/shim.c")
        .arg("-o")
        .arg(&object)
        .status()
        .expect("cc")
        .success();
    assert!(ok, "ghostty/shim.c did not compile");
    let ok = Command::new("ar")
        .arg("crs")
        .arg(out.join("libtsshim.a"))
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
    println!("cargo:rustc-link-lib=static=tsshim");
    println!("cargo:rustc-link-lib=static=ghostty-vt");
}
