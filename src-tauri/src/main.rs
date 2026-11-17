// DESIGN.md 4.2: serux-app is Tauri wiring only, no business logic.
// Hide the extra console window that Windows opens for release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    serux_app::run();
}
