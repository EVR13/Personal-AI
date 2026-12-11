use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use tauri::{AppHandle, Manager};
use tempfile::NamedTempFile;

use crate::app_activity::notifications;

#[derive(Default)]
pub(crate) struct GraphifyNotifications(Mutex<()>);

impl GraphifyNotifications {
    fn lock(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.0
            .lock()
            .map_err(|_| "Could not access Graphify notification settings.".to_owned())
    }
}

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
struct ReminderSettings {
    enabled: bool,
    last_by_vault: BTreeMap<String, u64>,
}

#[cfg(any(windows, test))]
impl ReminderSettings {
    fn allows(&self, vault_key: &str, modified_ms: u64) -> bool {
        self.enabled
            && self
                .last_by_vault
                .get(vault_key)
                .is_none_or(|previous| modified_ms > *previous)
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|folder| folder.join("evr-graphify-notifications.json"))
        .map_err(|error| format!("Could not locate EVR app data. {error}"))
}

fn read_settings(path: &Path) -> Result<ReminderSettings, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("Could not read Graphify notification settings. {error}")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(ReminderSettings::default()),
        Err(error) => Err(format!(
            "Could not read Graphify notification settings. {error}"
        )),
    }
}

fn write_settings(path: &Path, settings: &ReminderSettings) -> Result<(), String> {
    fn write(path: &Path, settings: &ReminderSettings) -> io::Result<()> {
        let folder = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing EVR app data folder."))?;
        fs::create_dir_all(folder)?;
        let mut pending = NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut pending, settings).map_err(io::Error::other)?;
        pending.as_file().sync_all()?;
        pending.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    write(path, settings)
        .map_err(|error| format!("Could not save Graphify notification settings. {error}"))
}

#[tauri::command]
pub(crate) async fn load_graphify_notifications(app: AppHandle) -> Result<Option<bool>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !notifications::available(&app) {
            return Ok(None);
        }

        let state = app.state::<GraphifyNotifications>();
        let _guard = state.lock()?;
        Ok(Some(read_settings(&settings_path(&app)?)?.enabled))
    })
    .await
    .map_err(|_| "Could not finish loading Graphify notifications.".to_owned())?
}

#[tauri::command]
pub(crate) async fn set_graphify_notifications(
    app: AppHandle,
    enabled: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !notifications::available(&app) {
            return Err("Graphify notifications require the installed Windows app.".to_owned());
        }

        let state = app.state::<GraphifyNotifications>();
        let _guard = state.lock()?;
        let path = settings_path(&app)?;
        let mut settings = read_settings(&path)?;
        settings.enabled = enabled;
        write_settings(&path, &settings)
    })
    .await
    .map_err(|_| "Could not finish saving Graphify notifications.".to_owned())?
}

#[cfg(windows)]
pub(crate) fn request_if_due(app: &AppHandle) -> Result<(), String> {
    use std::time::UNIX_EPOCH;

    use super::{
        GraphifyStatus, graphify_rebuild, inspect_graphify_export, open_database,
        open_graphify_export, selected_vault_path, vault_scope,
    };
    use crate::windows_notifications;

    if !notifications::hidden_to_tray(app)? {
        return Ok(());
    }

    let state = app.state::<GraphifyNotifications>();
    let path = settings_path(app)?;
    {
        let _guard = state.lock()?;
        if !read_settings(&path)?.enabled {
            return Ok(());
        }
    }

    let Some(vault) = selected_vault_path(&open_database(app)?)? else {
        return Ok(());
    };
    let vault_path = Path::new(&vault);
    let GraphifyStatus::Readable {
        modified_ms: Some(modified_ms),
        rebuild_recommended: true,
        ..
    } = inspect_graphify_export(vault_path)
    else {
        return Ok(());
    };

    // Keep the final consent check, deduplication write, and request ordered.
    let _guard = state.lock()?;
    let settings = read_settings(&path)?;
    if !settings.enabled
        || selected_vault_path(&open_database(app)?)?.as_deref() != Some(vault.as_str())
        || graphify_rebuild::has_prepared_rebuild(app, vault_path)?
    {
        return Ok(());
    }

    let Some((folder, file)) = open_graphify_export(vault_path)? else {
        return Ok(());
    };
    let current_modified_ms = file
        .metadata()
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok());
    let vault_key = format!("{:02x?}", vault_scope(&folder));

    if current_modified_ms != Some(modified_ms)
        || !settings.allows(&vault_key, modified_ms)
        || !notifications::hidden_to_tray(app)?
    {
        return Ok(());
    }

    let mut recorded = settings.clone();
    recorded.last_by_vault.insert(vault_key, modified_ms);
    write_settings(&path, &recorded)?;

    if let Err(error) = windows_notifications::send_graphify_rebuild(app) {
        write_settings(&path, &settings)?;
        return Err(error.to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphify_reminders_start_off_and_remember_the_latest_export_per_vault() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("evr-graphify-notifications.json");

        let mut settings = read_settings(&path).unwrap();
        assert!(!settings.allows("first-vault", 100));

        settings.enabled = true;
        assert!(settings.allows("first-vault", 100));
        settings.last_by_vault.insert("first-vault".to_owned(), 100);
        write_settings(&path, &settings).unwrap();

        let mut reloaded = read_settings(&path).unwrap();
        assert!(!reloaded.allows("first-vault", 99));
        assert!(!reloaded.allows("first-vault", 100));
        assert!(reloaded.allows("first-vault", 101));
        assert!(reloaded.allows("second-vault", 100));

        reloaded.enabled = false;
        write_settings(&path, &reloaded).unwrap();
        assert!(!read_settings(&path).unwrap().allows("first-vault", 101));
    }
}
