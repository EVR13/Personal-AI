use std::path::{Component, Path, Prefix};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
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

fn run_approved(
    connection: &mut Connection,
    id: i64,
    open_folder: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    // Keep the approval stable until the launch request returns.
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;

    let routine = transaction
        .query_row(
            "SELECT id, name, folder, approved FROM folder_routines WHERE id = ?1",
            [id],
            routine_from_row,
        )
        .optional()
        .map_err(database_error)?
        .ok_or_else(|| "That routine is unavailable. Refresh saved routines.".to_owned())?;

    if !routine.approved {
        return Err("This routine needs approval. Refresh saved routines to review it.".to_owned());
    }

    let path = Path::new(&routine.folder);
    if !path.is_absolute() {
        return Err("The saved folder path is invalid. Teach a new routine.".to_owned());
    }

    let folder = resolve_folder(path).map_err(|_| {
        "The saved folder is unavailable. Restore it or teach a new routine.".to_owned()
    })?;
    if folder != routine.folder {
        return Err(
            "The saved path now points to a different folder. Teach a new routine.".to_owned(),
        );
    }

    open_folder(&folder)
}

#[cfg(windows)]
fn open_in_explorer(folder: &str) -> Result<(), String> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
        ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    // Keep a directory handle without delete sharing during the handoff to Explorer.
    let directory = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(folder)
        .map_err(|error| format!("Could not access the saved folder. {error}"))?;
    let metadata = directory
        .metadata()
        .map_err(|error| format!("Could not verify the saved folder. {error}"))?;

    if !metadata.is_dir()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || resolve_folder(Path::new(folder))? != folder
    {
        return Err("The saved folder changed. Restore it or teach a new routine.".to_owned());
    }

    let wide_folder: Vec<u16> = folder.encode_utf16().chain(std::iter::once(0)).collect();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("explore"),
        lpFile: PCWSTR(wide_folder.as_ptr()),
        lpClass: w!("Folder"),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // COM initialization and cleanup belong on the same worker thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok() }
        .map_err(|error| format!("Could not prepare File Explorer. {error}"))?;
    // The folder buffer and request remain valid through the synchronous call.
    let result = unsafe { ShellExecuteExW(&mut request) };
    unsafe { CoUninitialize() };

    result.map_err(|error| format!("File Explorer could not open the saved folder. {error}"))
}

#[cfg(not(windows))]
fn open_in_explorer(_folder: &str) -> Result<(), String> {
    Err("Folder routines can run on Windows.".to_owned())
}

#[tauri::command]
pub(crate) async fn run_folder_routine(app: AppHandle, id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut connection = open_database(&app)?;
        run_approved(&mut connection, id, open_in_explorer)
    })
    .await
    .map_err(|_| "Could not finish running the folder routine.".to_owned())?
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

    #[cfg(windows)]
    #[test]
    fn run_uses_current_approval_and_the_exact_saved_path() {
        let fixture = tempfile::tempdir().unwrap();
        let folder = resolve_folder(fixture.path()).unwrap();
        let database = fixture.path().join("settings.sqlite3");
        let mut connection = Connection::open(&database).unwrap();
        migrate(&mut connection).unwrap();

        let saved = save_approved(&connection, "Budget review", &folder).unwrap();
        let other = Connection::open(&database).unwrap();
        other.busy_timeout(std::time::Duration::ZERO).unwrap();

        run_approved(&mut connection, saved.id, |path| {
            assert_eq!(path, folder.as_str());
            let error = other
                .execute(
                    "UPDATE folder_routines SET approved = 0 WHERE id = ?1",
                    [saved.id],
                )
                .unwrap_err();
            assert_eq!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            Ok(())
        })
        .unwrap();

        change_approval(&other, saved.id, false).unwrap();
        assert!(
            run_approved(&mut connection, saved.id, |_| panic!(
                "opened a revoked routine"
            ))
            .is_err()
        );
        assert!(
            run_approved(&mut connection, saved.id + 1, |_| panic!(
                "opened an unknown routine"
            ))
            .is_err()
        );
    }

    #[cfg(windows)]
    #[test]
    fn run_rejects_missing_files_and_noncanonical_targets() {
        let fixture = tempfile::tempdir().unwrap();
        let folder = resolve_folder(fixture.path()).unwrap();
        let file = Path::new(&folder).join("test.txt");
        std::fs::write(&file, "Test fixture").unwrap();

        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();

        for (name, path) in [
            ("Missing folder", format!(r"{folder}\missing")),
            ("Regular file", file.to_str().unwrap().to_owned()),
            ("Changed path", format!(r"{folder}\.")),
        ] {
            let saved = save_approved(&connection, name, &path).unwrap();
            assert!(run_approved(&mut connection, saved.id, |_| panic!("opened {name}")).is_err());
        }
    }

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
