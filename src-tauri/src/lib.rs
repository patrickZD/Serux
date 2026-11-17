//! Serux desktop shell. Wires Tauri to the library crates (DESIGN.md 4.2).

#[cfg(any(debug_assertions, test))]
pub mod bench;
pub mod terminal;

/// Start the application. Errors from the Tauri runtime are fatal at startup.
pub fn run() {
    let builder = tauri::Builder::default().manage(terminal::Sessions::default());
    // A command can only be registered once (Tauri rejects duplicates), so the
    // debug set includes the release commands too.
    #[cfg(not(debug_assertions))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        terminal::terminal_open,
        terminal::terminal_input,
        terminal::terminal_resize,
        terminal::terminal_close,
    ]);
    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        terminal::terminal_open,
        terminal::terminal_input,
        terminal::terminal_resize,
        terminal::terminal_close,
        bench::bench_stream,
        bench::bench_report,
    ]);
    builder
        .run(tauri::generate_context!())
        // The only place a generic failure is acceptable: the process cannot
        // continue without a window runtime (CLAUDE.md error rules).
        .expect("failed to run the Serux application");
}
