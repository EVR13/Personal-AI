use rusqlite::{OptionalExtension, params};
use tauri::{AppHandle, Window};
use tauri_plugin_dialog::DialogExt;

use crate::connection_settings::{database_error, open_database};

pub(crate) fn selected_vault_path(
    connection: &rusqlite::Connection,
) -> Result<Option<String>, String> {
    connection
        .query_row("SELECT path FROM obsidian_vault WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(database_error)
}

#[tauri::command]
pub async fn load_obsidian_vault(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || selected_vault_path(&open_database(&app)?))
        .await
        .map_err(|_| "Could not finish loading the selected vault.".to_owned())?
}
#[tauri::command]
pub async fn choose_obsidian_vault(
    app: AppHandle,
    window: Window,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let selection = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Choose your Obsidian vault folder")
            .blocking_pick_folder();

        let Some(selection) = selection else {
            return Ok(None);
        };

        let folder = selection
            .into_path()
            .map_err(|_| "Choose a folder EVR can access through Windows.".to_owned())?;
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("The selected folder is unavailable. Choose it again.".to_owned());
        }

        let path = folder
            .into_os_string()
            .into_string()
            .map_err(|_| "EVR could not store the selected folder name.".to_owned())?;

        open_database(&app)?
            .execute(
                "INSERT INTO obsidian_vault (id, path) VALUES (1, ?1)
                 ON CONFLICT (id) DO UPDATE SET path = excluded.path",
                params![&path],
            )
            .map_err(database_error)?;

        Ok(Some(path))
    })
    .await
    .map_err(|_| "Could not finish selecting the vault.".to_owned())?
}

#[tauri::command]
pub async fn disconnect_obsidian_vault(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        open_database(&app)?
            .execute("DELETE FROM obsidian_vault WHERE id = 1", [])
            .map_err(database_error)?;

        Ok(())
    })
    .await
    .map_err(|_| "Could not finish disconnecting the vault.".to_owned())?
}
