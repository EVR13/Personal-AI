use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ConnectionSettings {
    pub port: u16,
    pub model: String,
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            port: 5985,
            model: "prism-ml/bonsai-27b".to_owned(),
        }
    }
}

impl ConnectionSettings {
    pub(crate) fn validate(mut self) -> Result<Self, String> {
        if self.port == 0 {
            return Err("Enter a port between 1 and 65535.".to_owned());
        }

        let model = self.model.trim();
        if model.is_empty() || model.encode_utf16().count() > 200 {
            return Err("Enter a model ID between 1 and 200 characters.".to_owned());
        }
        if model.chars().any(char::is_control) {
            return Err("The model ID must be on one line without control characters.".to_owned());
        }

        self.model = model.to_owned();
        Ok(self)
    }
}

pub(crate) fn database_error(error: rusqlite::Error) -> String {
    format!("Could not access EVR settings. {error}")
}

pub(crate) fn migrate(connection: &mut Connection) -> Result<(), String> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let version: i32 = transaction
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(database_error)?;

    if !(0..=6).contains(&version) {
        return Err(format!(
            "EVR cannot open settings with database version {version}."
        ));
    }

    if version == 0 {
        transaction
            .execute_batch(
                "CREATE TABLE connection_settings (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                    model TEXT NOT NULL
                );",
            )
            .map_err(database_error)?;
    }

    if version < 2 {
        transaction
            .execute_batch(
                "CREATE TABLE obsidian_vault (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    path TEXT NOT NULL
                );
                PRAGMA user_version = 2;",
            )
            .map_err(database_error)?;
    }

    if version < 3 {
        transaction
            .execute_batch(
                "CREATE TABLE response_preferences (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    wording TEXT NOT NULL
                );
                PRAGMA user_version = 3;",
            )
            .map_err(database_error)?;
    }

    if version < 4 {
        transaction
            .execute_batch(
                "CREATE TABLE folder_routines (
                    id INTEGER PRIMARY KEY CHECK (id BETWEEN 1 AND 9007199254740991),
                    name TEXT NOT NULL,
                    name_key TEXT NOT NULL UNIQUE,
                    folder TEXT NOT NULL,
                    approved INTEGER NOT NULL CHECK (approved IN (0, 1))
                );
                PRAGMA user_version = 4;",
            )
            .map_err(database_error)?;
    }

    if version < 5 {
        transaction
            .execute_batch(
                "ALTER TABLE folder_routines ADD COLUMN checklist_vault TEXT;
                 ALTER TABLE folder_routines ADD COLUMN checklist_path TEXT
                    CHECK ((checklist_vault IS NULL) = (checklist_path IS NULL));
                 ALTER TABLE folder_routines ADD COLUMN revision INTEGER NOT NULL DEFAULT 0
                    CHECK (revision BETWEEN 0 AND 9007199254740991);
                 PRAGMA user_version = 5;",
            )
            .map_err(database_error)?;
    }
    if version < 6 {
        transaction
            .execute_batch(
                "CREATE TABLE learning_consent (
                    vault_scope BLOB PRIMARY KEY NOT NULL,
                    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
                    revision INTEGER NOT NULL CHECK (revision > 0)
                 );
                 CREATE TABLE learning_history (
                    id INTEGER PRIMARY KEY,
                    vault_scope BLOB NOT NULL,
                    created_ms INTEGER NOT NULL,
                    model TEXT NOT NULL,
                    outcome TEXT NOT NULL CHECK (
                        outcome IN ('pending', 'saved', 'skipped', 'duplicate', 'unavailable', 'failed', 'cancelled')
                    ),
                    memory_kind TEXT,
                    note_name TEXT,
                    evidence_key BLOB,
                    UNIQUE (vault_scope, evidence_key)
                 );
                 CREATE INDEX learning_history_scope ON learning_history(vault_scope, id DESC);
                 PRAGMA user_version = 6;",
            )
            .map_err(database_error)?;
    }

    transaction.commit().map_err(database_error)
}

pub(crate) fn settings_database_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|directory| directory.join("evr-settings.sqlite3"))
        .map_err(|error| format!("Could not locate EVR app data. {error}"))
}

pub(crate) fn open_database(app: &AppHandle) -> Result<Connection, String> {
    let path = settings_database_path(app)?;
    let directory = path
        .parent()
        .ok_or_else(|| "Could not locate the EVR app data folder.".to_owned())?;
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("Could not create the EVR app data folder. {error}"))?;

    let mut connection = Connection::open(path).map_err(database_error)?;
    migrate(&mut connection)?;
    Ok(connection)
}

pub(crate) fn read_settings(connection: &Connection) -> Result<ConnectionSettings, String> {
    let saved = connection
        .query_row(
            "SELECT port, model FROM connection_settings WHERE id = 1",
            [],
            |row| {
                Ok(ConnectionSettings {
                    port: row.get(0)?,
                    model: row.get(1)?,
                })
            },
        )
        .optional()
        .map_err(database_error)?;

    saved.unwrap_or_default().validate()
}

fn write_settings(
    connection: &Connection,
    settings: ConnectionSettings,
) -> Result<ConnectionSettings, String> {
    let settings = settings.validate()?;
    connection
        .execute(
            "INSERT INTO connection_settings (id, port, model)
             VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET
                port = excluded.port,
                model = excluded.model",
            params![settings.port, &settings.model],
        )
        .map_err(database_error)?;

    Ok(settings)
}

#[tauri::command]
pub async fn load_connection_settings(app: AppHandle) -> Result<ConnectionSettings, String> {
    tauri::async_runtime::spawn_blocking(move || read_settings(&open_database(&app)?))
        .await
        .map_err(|_| "Could not finish loading LM Studio settings.".to_owned())?
}

#[tauri::command]
pub async fn save_connection_settings(
    app: AppHandle,
    settings: ConnectionSettings,
) -> Result<ConnectionSettings, String> {
    tauri::async_runtime::spawn_blocking(move || write_settings(&open_database(&app)?, settings))
        .await
        .map_err(|_| "Could not finish saving LM Studio settings.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_schema_two_and_preserves_the_saved_model_and_vault() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE connection_settings (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                    model TEXT NOT NULL
                );
                CREATE TABLE obsidian_vault (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    path TEXT NOT NULL
                );
                INSERT INTO connection_settings VALUES (1, 5990, 'local/existing-model');
                INSERT INTO obsidian_vault VALUES (1, 'existing-test-vault');
                PRAGMA user_version = 2;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        let settings = read_settings(&connection).unwrap();
        assert_eq!(settings.port, 5990);
        assert_eq!(settings.model, "local/existing-model");
        assert_eq!(
            crate::obsidian_vault::selected_vault_path(&connection)
                .unwrap()
                .as_deref(),
            Some("existing-test-vault"),
        );

        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM response_preferences", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn upgrades_version_one_without_changing_saved_connection_settings() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE connection_settings (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
                    model TEXT NOT NULL
                );
                INSERT INTO connection_settings VALUES (1, 5986, 'local/existing-model');
                PRAGMA user_version = 1;",
            )
            .unwrap();

        migrate(&mut connection).unwrap();

        let saved = read_settings(&connection).unwrap();
        assert_eq!(saved.port, 5986);
        assert_eq!(saved.model, "local/existing-model");
        let version: i32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 6);
        let vault_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM obsidian_vault", [], |row| row.get(0))
            .unwrap();
        assert_eq!(vault_count, 0);
    }

    #[test]
    fn uses_defaults_and_preserves_saved_values_when_migration_runs_again() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        let defaults = read_settings(&connection).unwrap();
        assert_eq!(defaults.port, 5985);
        assert_eq!(defaults.model, "prism-ml/bonsai-27b");

        let saved = write_settings(
            &connection,
            ConnectionSettings {
                port: 5986,
                model: "  local/test-model  ".to_owned(),
            },
        )
        .unwrap();

        migrate(&mut connection).unwrap();
        assert_eq!(saved.model, "local/test-model");
        assert_eq!(read_settings(&connection).unwrap(), saved);
    }

    #[test]
    fn rejects_invalid_settings_without_overwriting_the_saved_values() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        let saved = write_settings(&connection, ConnectionSettings::default()).unwrap();

        for settings in [
            ConnectionSettings {
                port: 0,
                model: "local/test-model".to_owned(),
            },
            ConnectionSettings {
                port: 5986,
                model: "   ".to_owned(),
            },
        ] {
            assert!(write_settings(&connection, settings).is_err());
        }

        assert_eq!(read_settings(&connection).unwrap(), saved);
    }
}
