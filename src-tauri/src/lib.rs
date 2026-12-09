mod chat;
mod chat_control;
mod chat_prompt;
mod chat_stream;
mod connection_settings;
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
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(chat_control::ActiveChat::default())
        .invoke_handler(tauri::generate_handler![
            greet,
            chat::send_chat,
            chat::stop_chat,
            connection_settings::load_connection_settings,
            connection_settings::save_connection_settings,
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
