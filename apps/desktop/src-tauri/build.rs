fn main() {
    // The sidecar is named ptyra-<target triple> before bundling.
    println!(
        "cargo:rustc-env=PTYRA_TARGET={}",
        std::env::var("TARGET").expect("TARGET")
    );
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "open_tile",
            "close_tile",
            "send_keys",
            "paste",
            "answer",
            "focus",
            "resize",
            "search_blocks",
            "split",
            "close_pane",
            "zoom",
            "recent_destinations",
            "remember_destination",
            "create_tab",
            "get_panels",
            "set_panels",
            "snapshot",
            "set_split_menu",
            "bounce",
            "set_badge",
            "notify",
            "restart",
            "bench_mode",
            "bench_push",
            "bench_done",
            "bench_fail",
        ]),
    ))
    .expect("tauri build");
}
