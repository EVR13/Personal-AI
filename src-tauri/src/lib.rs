mod chat;
mod chat_control;
mod chat_prompt;
mod chat_stream;
mod connection_settings;
#[cfg(windows)]
mod desktop_tray;
mod folder_routines;
mod graphify;
mod lm_studio;
mod memory;
mod memory_recall;
mod memory_suggestion;
mod obsidian_vault;
mod response_preferences;
mod vault_note;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(windows)]
    let builder = builder.setup(|app| {
        if let Err(error) = desktop_tray::install(app) {
            eprintln!("EVR could not set up the Windows tray. {error}");
        }
        Ok(())
    });

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(chat_control::ActiveChat::default())
        .manage(folder_routines::RoutineDraft::default())
        .invoke_handler(tauri::generate_handler![
            greet,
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
            memory::list_memories,
            memory::correct_memory,
            memory::forget_memory
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
