//! Serux desktop shell. Wires Tauri to the library crates (DESIGN.md 4.2).

#[cfg(any(debug_assertions, test))]
pub mod bench;

/// Start the application. Errors from the Tauri runtime are fatal at startup.
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        bench::bench_stream,
        bench::bench_report
    ]);
    builder
        .run(tauri::generate_context!())
        // The only place a generic failure is acceptable: the process cannot
        // continue without a window runtime (CLAUDE.md error rules).
        .expect("failed to run the Serux application");
}
