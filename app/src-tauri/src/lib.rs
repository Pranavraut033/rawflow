// ponytail: no commands yet. The UI reads fixtures; the `rawflow --json` sidecar comes later (see PLAN.md).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
