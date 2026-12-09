use std::path::{Component, Path, Prefix};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Row, params};
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_dialog::DialogExt;

use crate::connection_settings::{database_error, open_database};

#[derive(Default)]
pub(crate) struct RoutineDraft(Mutex<Option<String>>);

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct FolderRoutine {
    id: i64,
    name: String,
    folder: String,
    approved: bool,
}

fn routine_from_row(row: &Row<'_>) -> rusqlite::Result<FolderRoutine> {
    Ok(FolderRoutine {
        id: row.get(0)?,
        name: row.get(1)?,
        folder: row.get(2)?,
        approved: row.get(3)?,
    })
}

fn read_routines(connection: &Connection) -> Result<Vec<FolderRoutine>, String> {
    let mut statement = connection
        .prepare("SELECT id, name, folder, approved FROM folder_routines ORDER BY id")
        .map_err(database_error)?;
    let rows = statement
        .query_map([], routine_from_row)
        .map_err(database_error)?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(database_error)
}

fn save_approved(
    connection: &Connection,
    name: &str,
    folder: &str,
) -> Result<FolderRoutine, String> {
    let name = name.trim();
    if name.is_empty() || name.encode_utf16().count() > 60 || name.chars().any(char::is_control) {
        return Err("Enter a routine name between 1 and 60 characters on one line.".to_owned());
    }

    let count = connection
        .execute(
            "INSERT INTO folder_routines (name, name_key, folder, approved)
             VALUES (?1, ?2, ?3, 1)
             ON CONFLICT (name_key) DO NOTHING",
            params![name, name.to_lowercase(), folder],
        )
        .map_err(database_error)?;
    if count == 0 {
        return Err("That routine name is already saved. Choose another name.".to_owned());
    }

    Ok(FolderRoutine {
        id: connection.last_insert_rowid(),
        name: name.to_owned(),
        folder: folder.to_owned(),
        approved: true,
    })
}

fn change_approval(
    connection: &Connection,
    id: i64,
    approved: bool,
) -> Result<FolderRoutine, String> {
    connection
        .query_row(
            "UPDATE folder_routines SET approved = ?1 WHERE id = ?2
             RETURNING id, name, folder, approved",
            params![approved, id],
            routine_from_row,
        )
        .optional()
        .map_err(database_error)?
        .ok_or_else(|| "That routine is unavailable. Refresh saved routines.".to_owned())
}

fn resolve_folder(folder: &Path) -> Result<String, String> {
    let resolved = folder
        .canonicalize()
        .map_err(|_| "That folder is unavailable. Choose it again.".to_owned())?;
    if !resolved.is_dir() {
        return Err("Choose a folder in File Explorer.".to_owned());
    }

    let path = resolved
        .to_str()
        .ok_or_else(|| "EVR could not store that folder path.".to_owned())?;
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if !matches!(
        Path::new(path).components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    ) {
        return Err("Choose a folder on a Windows drive, such as C: or D:.".to_owned());
    }

    Ok(path.to_owned())
}

#[tauri::command]
pub(crate) async fn choose_routine_folder(
    app: AppHandle,
    window: Window,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let selection = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Choose the folder for this routine")
            .blocking_pick_folder();

        let Some(selection) = selection else {
            return Ok(None);
        };

        let folder = selection
            .into_path()
            .map_err(|_| "Choose a folder EVR can access through Windows.".to_owned())?;
        let folder = resolve_folder(&folder)?;
        let state = app.state::<RoutineDraft>();
        *state
            .0
            .lock()
            .map_err(|_| "Could not store the folder selection.")? = Some(folder.clone());

        Ok(Some(folder))
    })
    .await
    .map_err(|_| "Could not finish choosing a routine folder.".to_owned())?
}

#[tauri::command]
pub(crate) async fn approve_folder_routine(
    app: AppHandle,
    name: String,
    folder: String,
) -> Result<FolderRoutine, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RoutineDraft>();
        let mut draft = state
            .0
            .lock()
            .map_err(|_| "Could not read the folder selection.")?;
        if draft.as_deref() != Some(folder.as_str())
            || resolve_folder(Path::new(&folder))? != folder
        {
            return Err("Choose the folder again before approving this routine.".to_owned());
        }

        let routine = save_approved(&open_database(&app)?, &name, &folder)?;
        *draft = None;
        Ok(routine)
    })
    .await
    .map_err(|_| "Could not finish saving the routine.".to_owned())?
}

#[tauri::command]
pub(crate) async fn load_folder_routines(app: AppHandle) -> Result<Vec<FolderRoutine>, String> {
    tauri::async_runtime::spawn_blocking(move || read_routines(&open_database(&app)?))
        .await
        .map_err(|_| "Could not finish loading saved routines.".to_owned())?
}

#[tauri::command]
pub(crate) async fn set_folder_routine_approval(
    app: AppHandle,
    id: i64,
    approved: bool,
) -> Result<FolderRoutine, String> {
    tauri::async_runtime::spawn_blocking(move || {
        change_approval(&open_database(&app)?, id, approved)
    })
    .await
    .map_err(|_| "Could not finish changing routine approval.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_settings::migrate;

    #[test]
    fn upgrades_schema_three_and_remembers_approval_and_revocation() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("settings.sqlite3");
        let mut connection = Connection::open(&database).unwrap();

        connection
            .execute_batch(
                "CREATE TABLE connection_settings (id INTEGER PRIMARY KEY, port INTEGER, model TEXT);
                 CREATE TABLE obsidian_vault (id INTEGER PRIMARY KEY, path TEXT);
                 CREATE TABLE response_preferences (id INTEGER PRIMARY KEY, wording TEXT);
                 INSERT INTO connection_settings VALUES (1, 5990, 'local/test-model');
                 INSERT INTO obsidian_vault VALUES (1, 'test-vault');
                 INSERT INTO response_preferences VALUES (1, 'Prefer short replies.');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        migrate(&mut connection).unwrap();

        assert_eq!(
            crate::connection_settings::read_settings(&connection)
                .unwrap()
                .port,
            5990
        );
        assert_eq!(
            crate::obsidian_vault::selected_vault_path(&connection)
                .unwrap()
                .as_deref(),
            Some("test-vault")
        );
        let wording: String = connection
            .query_row(
                "SELECT wording FROM response_preferences WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(wording, "Prefer short replies.");

        let saved = save_approved(&connection, "Budget review", r"D:\Budget").unwrap();
        drop(connection);

        let connection = Connection::open(&database).unwrap();
        assert!(read_routines(&connection).unwrap()[0].approved);
        change_approval(&connection, saved.id, false).unwrap();
        drop(connection);

        let connection = Connection::open(&database).unwrap();
        let routines = read_routines(&connection).unwrap();
        assert_eq!(routines[0].id, saved.id);
        assert_eq!(routines[0].folder, saved.folder);
        assert!(!routines[0].approved);
    }

    #[test]
    fn a_duplicate_name_cannot_replace_an_approved_target() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();

        let original = save_approved(&connection, "Budget review", r"D:\Budget").unwrap();
        assert!(save_approved(&connection, " BUDGET REVIEW ", r"D:\Other").is_err());
        assert_eq!(read_routines(&connection).unwrap(), vec![original]);
    }
}
