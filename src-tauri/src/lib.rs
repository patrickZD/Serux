//! Serux desktop shell. Wires Tauri to the library crates (DESIGN.md 4.2).

pub mod action_ledger;
pub mod ai_approval;
pub mod ai_approve;
pub mod ai_commands;
pub mod ai_console;
pub mod ai_exec;
pub mod ai_exec_report;
pub mod ai_reader;
pub mod ai_remember;
pub mod ai_stop;
pub mod ai_suggest;
pub mod aside_chat;
pub mod attach_commands;
pub mod audit_queue;
pub mod backlog;
#[cfg(any(debug_assertions, test))]
pub mod bench;
pub mod catalog;
pub mod chat_log;
pub mod checkpoint_commands;
pub mod checkpoint_state;
pub mod code_save;
pub mod conversation_commands;
pub mod conversation_hub;
pub mod conversation_resume;
pub mod conversation_sink;
pub mod device_session;
pub mod egress;
pub mod endpoint_commands;
pub mod endpoint_runtime;
pub mod endpoint_test;
#[cfg(test)]
mod exec_e2e;
pub mod exec_mirror;
pub mod export_commands;
pub mod external_link;
pub mod feedback_commands;
pub mod host_stats;
pub mod inline_chat;
pub mod keymap_commands;
pub mod local_shell;
#[cfg(test)]
mod local_shell_isolation_tests;
#[cfg(test)]
mod login_canary;
pub mod mode_state;
pub mod open_serial;
pub mod pending_events;
pub mod recent_commands;
pub mod recording_pump;
pub mod rules_commands;
pub mod screen_stream;
pub mod search_commands;
pub mod serial;
pub mod serial_commands;
pub mod serial_login;
pub mod serial_monitor;
pub mod serial_session;
pub mod session_list;
pub mod session_settings;
pub mod settings;
pub mod skill_commands;
pub mod skill_draft;
pub mod skill_roots;
pub mod ssh_commands;
pub mod ssh_monitor;
pub mod ssh_password;
pub mod ssh_prompt;
pub mod ssh_session;
pub mod startup;
pub mod storage_commands;
pub mod sudo_secret;
pub mod suggestions;
pub mod term_model;
pub mod terminal;
pub mod timeline_commands;
pub mod tx_record;
pub mod update;
pub mod web_runtime;

/// The commands the UI may call. One list, so a release build and a debug
/// build cannot drift apart; the debug-only benchmark commands are added to it.
macro_rules! app_handler {
    ($($extra:path),* $(,)?) => {
        tauri::generate_handler![
            terminal::terminal_open,
            terminal::terminal_input,
            terminal::terminal_lease,
            terminal::terminal_takeover,
            terminal::terminal_resize,
            terminal::terminal_set_view,
            terminal::terminal_close,
            terminal::session_reattach,
            serial::serial_list_ports,
            serial::serial_permission_hint,
            serial_commands::session_open_serial,
            serial_commands::session_close,
            session_list::session_list,
            session_list::session_settings,
            ssh_password::device_ssh_passwords,
            serial_login::device_login_passwords,
            serial_login::device_login_password_delete,
            ssh_password::device_ssh_password_delete,
            local_shell::local_shell_items,
            local_shell::local_shell_open,
            recent_commands::session_recent,
            recent_commands::session_last_serial,
            storage_commands::storage_usage,
            storage_commands::storage_clean,
            code_save::code_save,
            feedback_commands::ai_feedback,
            feedback_commands::ai_feedback_list,
            skill_commands::ai_skills,
            skill_draft::skill_draft_ready,
            skill_draft::skill_draft_generate,
            skill_draft::skill_draft_stop,
            skill_draft::skill_draft_check,
            skill_draft::skill_draft_save,
            skill_draft::skill_export_pick_folder,
            skill_draft::skill_export,
            export_commands::export_list,
            export_commands::export_text_log,
            export_commands::export_session_dir,
            external_link::open_external_url,
            export_commands::record_search,
            export_commands::record_window,
            export_commands::record_tail,
            export_commands::record_range,
            timeline_commands::timeline_open,
            timeline_commands::timeline_page,
            timeline_commands::timeline_close,
            serial_commands::session_send_break,
            serial_commands::session_paste,
            ssh_commands::session_open_ssh,
            ssh_commands::session_reconnect,
            ssh_commands::session_answer,
            host_stats::host_sample,
            keymap_commands::keymap_get,
            keymap_commands::keymap_set,
            settings::settings_get,
            settings::settings_set,
            settings::settings_pick_sessions_dir,
            settings::settings_set_sessions_dir,
            startup::take_recovery_notice,
            catalog::catalog_get,
            catalog::device_create,
            catalog::device_update,
            catalog::device_delete,
            catalog::tag_create,
            catalog::tag_rename,
            catalog::tag_set_color,
            catalog::tag_delete_impact,
            catalog::tag_delete,
            catalog::tag_search,
            audit_queue::device_ai_set,
            audit_queue::tag_terms_set,
            endpoint_commands::endpoint_list,
            endpoint_commands::endpoint_save,
            endpoint_commands::endpoint_delete,
            endpoint_commands::endpoint_set_default,
            endpoint_commands::endpoint_efforts,
            endpoint_test::endpoint_test,
            search_commands::search_list,
            search_commands::search_save,
            search_commands::search_delete,
            search_commands::search_set_enabled,
            search_commands::search_set_domains,
            search_commands::search_set_private_hosts,
            search_commands::search_set_proxy,
            search_commands::search_test,
            attach_commands::attach_pick,
            attach_commands::attach_set_target,
            attach_commands::attach_image_bytes,
            attach_commands::attach_release,
            ai_commands::ai_link,
            ai_commands::ai_unlink,
            ai_commands::ai_linked,
            ai_commands::ai_attach,
            ai_commands::ai_detach,
            ai_commands::ai_send,
            ai_commands::ai_enqueue,
            ai_commands::ai_unqueue,
            ai_commands::ai_preview,
            ai_commands::ai_stop,
            ai_commands::ai_retry,
            ai_commands::ai_continue,
            ai_commands::ai_switch_endpoint,
            ai_commands::ai_new,
            ai_commands::ai_open_chat,
            ai_commands::ai_set_chat,
            ai_commands::ai_chats,
            ai_commands::ai_close_chat,
            ai_suggest::ai_mode_get,
            ai_suggest::ai_mode_set,
            ai_suggest::ai_suggestions,
            ai_suggest::ai_run_suggestion,
            ai_commands::ai_answer_web,
            ai_commands::ai_answer_pdf_password,
            ai_commands::ai_answer_user_action,
            ai_commands::ai_answer_question,
            ai_commands::ai_answer_approval,
            ai_commands::ai_open_approvals,
            inline_chat::inline_attach,
            inline_chat::inline_detach,
            inline_chat::inline_send,
            inline_chat::inline_stop,
            inline_chat::inline_retry,
            inline_chat::inline_switch_endpoint,
            inline_chat::inline_answer_web,
            inline_chat::inline_new,
            inline_chat::inline_to_panel,
            aside_chat::aside_ask,
            aside_chat::aside_stop,
            aside_chat::aside_answer_web,
            aside_chat::aside_close,
            rules_commands::rules_list,
            rules_commands::rules_remove,
            conversation_commands::conversation_list,
            conversation_commands::conversation_get_meta,
            conversation_commands::conversation_resume,
            conversation_commands::conversation_delete,
            conversation_commands::conversation_clear_all,
            checkpoint_commands::checkpoint_list,
            checkpoint_commands::checkpoint_impact,
            checkpoint_commands::checkpoint_rollback,
            update::update_check_startup,
            update::update_check_manual,
            update::update_download,
            update::update_install,
            update::update_skip,
            update::update_clear_skip,
            update::update_status,
            $($extra),*
        ]
    };
}

/// The main window, from its entry in `tauri.conf.json` (which has `create:
/// false` so it is made here). Made in code for one thing the file cannot say:
/// the page may read the clipboard, so "Paste" in the terminal's menu works
/// (DESIGN.md 3.1.10). Only the app's own page runs in it (strict CSP), and it
/// reads the clipboard only when the person chooses Paste.
fn open_main_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .ok_or("tauri.conf.json has no main window")?
        .clone();
    let webview = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?
        .enable_clipboard_access()
        .build()?;
    // DESIGN.md 4.14.8: Rust handles OS file drops. The window gets events
    // with positions and tokens, never paths (ADR-0064).
    let handle = app.handle().clone();
    webview.on_window_event(move |event| {
        if let tauri::WindowEvent::DragDrop(drag) = event {
            attach_commands::on_drag_drop(&handle, drag);
        }
    });
    Ok(())
}

/// Start the application. Errors from the Tauri runtime are fatal at startup.
pub fn run() {
    // Close sessions a crash left open before anything new can start (AC-52).
    let pending = startup::PendingNotice::default();
    pending.set(startup::run_recovery_in_default_home());
    // Then old records go, before anything can open a session (DESIGN.md 4.13.2).
    startup::clean_expired_in_default_home();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // ADR-0073: only Rust code calls the updater; the window gets no capability for it.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(terminal::Sessions::default())
        .manage(local_shell::LocalShells::default())
        .manage(serial_commands::LiveConnections::default())
        .manage(ssh_commands::SshConnections::default())
        .manage(std::sync::Arc::new(ssh_prompt::Prompts::default()))
        .manage(pending)
        .manage(host_stats::HostSamplerState::default())
        .manage(timeline_commands::Timelines::default())
        .manage(std::sync::Arc::new(update::UpdateState::default()))
        .setup(|app| {
            use tauri::Manager;
            // A device list that cannot be read stops the app instead of
            // starting empty, which would overwrite the real file on the next save.
            let home = serux_store::home::serux_home()?;
            std::fs::create_dir_all(&home)?;
            let state = catalog::CatalogState::open(home.clone()).map_err(|e| e.message)?;
            app.manage(state);
            // A queue file that cannot be read stops the app: skipping it would drop audit events.
            let queue = audit_queue::AuditQueue::open(&home).map_err(|e| e.to_string())?;
            app.manage(queue);
            let sessions = std::sync::Arc::new(device_session::DeviceSessions::new(home.clone()));
            let modes = std::sync::Arc::new(mode_state::ModeBook::default());
            let files = std::sync::Arc::new(conversation_sink::ConversationFiles::with_modes(
                home.clone(),
                modes.clone(),
            ));
            // The window reads the permission mode again when it changes (T141).
            let mode_emitter = app.handle().clone();
            modes.set_notifier(std::sync::Arc::new(move || {
                use tauri::Emitter;
                let _ = mode_emitter.emit("ai-mode", ());
            }));
            // Checkpoints before an approval and the bytes sent to devices (T146):
            // the conversation hub is the observer, set below with `AiState`.
            let observed = std::sync::Arc::clone(&sessions);
            app.manage(sessions);
            // The mirror strip under an SSH terminal: a display copy of exec output (T169).
            let mirror_emitter = app.handle().clone();
            app.manage(std::sync::Arc::new(exec_mirror::MirrorFeed::new(
                std::sync::Arc::new(move |event| {
                    use tauri::Emitter;
                    let _ = mirror_emitter.emit(exec_mirror::MIRROR_EVENT, event);
                }),
            )));
            app.manage(modes);
            app.manage(files);
            app.manage(std::sync::Arc::new(
                conversation_commands::SearchRegistry::default(),
            ));
            // The one side question (`/aside`) that may run (T186).
            app.manage(aside_chat::AsideChat::default());
            // Skill draft generations in flight and folders picked for one export (T195).
            app.manage(skill_draft::DraftGeneration::default());
            app.manage(skill_draft::ExportFolders::default());
            // The inline chat under a terminal selection: a conversation of its own (T149).
            app.manage(inline_chat::InlineChat::new(
                std::sync::Arc::new(ai_commands::TauriEnv::new(
                    app.handle().clone(),
                    home.clone(),
                )),
                tauri::async_runtime::handle().inner().clone(),
            ));
            let env = ai_commands::TauriEnv::new(app.handle().clone(), home);
            let emitter = app.handle().clone();
            let desk = std::sync::Arc::new(ai_approval::ApprovalDesk::new(std::sync::Arc::new(
                move |event| {
                    use tauri::Emitter;
                    let _ = emitter.emit(ai_approval::APPROVAL_EVENT, event);
                },
            )));
            app.manage(std::sync::Arc::clone(&desk));
            let ai = ai_commands::AiState::with_approvals(
                std::sync::Arc::new(env),
                tauri::async_runtime::handle().inner().clone(),
                desk,
            );
            // Action events reach the files of the conversation that owns them,
            // and a closed connection ends its tab's conversation (ADR-0062).
            observed.set_action_observer(ai.observer());
            app.manage(audit_queue::DeviceAuditSink(ai.audit_sink()));
            app.manage(ai);
            open_main_window(app)?;
            Ok(())
        });
    #[cfg(not(debug_assertions))]
    let builder = builder.invoke_handler(app_handler!());
    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(app_handler!(bench::bench_stream, bench::bench_report));
    builder
        .build(tauri::generate_context!())
        // The only place a generic failure is acceptable: the process cannot
        // continue without a window runtime (CLAUDE.md error rules).
        .expect("failed to build the Serux application")
        .run(|app, event| {
            // The shells of local terminals are child processes: end them with
            // the app, so none is left running (AC-146).
            if let tauri::RunEvent::Exit = event {
                use tauri::Manager;
                app.state::<local_shell::LocalShells>().close_all();
                // End the record of every open serial and SSH session, or the next
                // start reports this quit as an interrupted run. Best effort: the
                // app is going away and a failure here has nowhere to be shown.
                if let Some(sessions) =
                    app.try_state::<std::sync::Arc<device_session::DeviceSessions>>()
                {
                    let _ = sessions.close_all(time::OffsetDateTime::now_utc());
                }
                // A downloaded update is installed on exit by default (DESIGN.md
                // 4.18.3, ADR-0073 D6). The sessions above are closed first.
                update::install_on_exit(app);
            }
        });
}
