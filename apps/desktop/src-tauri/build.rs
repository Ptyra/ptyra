fn main() {
    // The sidecar is named ptyra-<target triple> before bundling.
    println!(
        "cargo:rustc-env=PTYRA_TARGET={}",
        std::env::var("TARGET").expect("TARGET")
    );
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "show",
            "send_keys",
            "paste",
            "answer",
            "focus",
            "resize",
            "create_tab",
            "search_blocks",
            "get_panels",
            "set_panels",
            "snapshot",
            "restart",
            "bench_mode",
            "bench_push",
            "bench_done",
            "bench_fail",
        ]),
    ))
    .expect("tauri build");
}
