//! Serux desktop shell. Wires Tauri to the library crates (DESIGN.md 4.2).

/// Start the application. Errors from the Tauri runtime are fatal at startup.
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        // The only place a generic failure is acceptable: the process cannot
        // continue without a window runtime (CLAUDE.md error rules).
        .expect("failed to run the Serux application");
}
