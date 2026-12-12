mod app_activity;
mod chat;
mod chat_control;
mod chat_prompt;
mod chat_stream;
mod connection_settings;
#[cfg(windows)]
mod desktop_tray;
mod diagnostics;
mod folder_routines;
mod graphify;
mod lm_studio;
mod memory;
mod memory_recall;
mod memory_suggestion;
mod obsidian_vault;
mod response_preferences;
mod vault_note;
#[cfg(windows)]
mod windows_notifications;
mod windows_startup;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    let context = tauri::generate_context!();

    #[cfg(windows)]
    let (builder, context) = windows_startup::configure(builder, context);

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(app_activity::AppActivity::default())
        .manage(app_activity::notifications::ActivityNotifications::default())
        .manage(chat_control::ActiveChat::default())
        .manage(diagnostics::DiagnosticHistory::default())
        .manage(folder_routines::RoutineDraft::default())
        .manage(memory::graphify_rebuild::RebuildState::default())
        .manage(memory::graphify_notifications::GraphifyNotifications::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            diagnostics::run_diagnostics,
            app_activity::load_app_activity,
            app_activity::set_app_activity_tracking,
            app_activity::load_activity_pattern,
            app_activity::notifications::sync_activity_notifications,
            windows_startup::load_windows_startup,
            windows_startup::set_windows_startup,
            chat::send_chat,
            chat::stop_chat,
            connection_settings::load_connection_settings,
            connection_settings::save_connection_settings,
            folder_routines::choose_routine_folder,
            folder_routines::approve_folder_routine,
            folder_routines::load_folder_routines,
            folder_routines::set_folder_routine_approval,
            folder_routines::run_folder_routine,
            folder_routines::choose_routine_checklist,
            lm_studio::detect_loaded_models,
            response_preferences::load_response_preferences,
            response_preferences::save_response_preferences,
            obsidian_vault::load_obsidian_vault,
            obsidian_vault::choose_obsidian_vault,
            obsidian_vault::disconnect_obsidian_vault,
            memory::remember_fact,
            memory::chat_learning::load_chat_learning,
            memory::chat_learning::set_chat_learning,
            memory::list_memories,
            memory::load_graphify_status,
            memory::graph_workspace::load_workspace_graph,
            memory::graphify_notifications::load_graphify_notifications,
            memory::graphify_notifications::set_graphify_notifications,
            memory::graphify_rebuild::prepare_graphify_rebuild,
            memory::graphify_rebuild::apply_graphify_rebuild,
            memory::graphify_rebuild::discard_graphify_rebuild,
            memory::correct_memory,
            memory::forget_memory
        ])
        .run(context)
        .expect("error while running tauri application");
}
