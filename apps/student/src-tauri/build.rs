fn main() {
    // Declarar los comandos permite dar a la ventana remota (PoliformaT) solo `exam_report`.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "agent_status",
        "agent_device",
        "agent_start",
        "agent_inventory",
        "agent_receipt",
        "agent_log",
        "agent_finish",
        "agent_event",
        "save_text_file",
        "open_exam_browser",
        "close_exam_browser",
        "reload_exam_browser",
        "exam_report",
        "system_user",
        "latest_version",
        "browser_state",
        "browser_select",
        "browser_close_tab",
        "browser_new_tab",
        "browser_go",
        "browser_action",
        "browser_reveal",
        "browser_background",
        "browser_ready",
        "open_test_browser",
        "app_ready",
    ])))
    .expect("tauri build");
}
