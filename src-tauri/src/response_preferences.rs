use rusqlite::{Connection, OptionalExtension};
use tauri::AppHandle;

use crate::connection_settings::{
    ConnectionSettings, database_error, open_database, read_settings,
};

const MAX_PREFERENCE_LENGTH: usize = 400;

fn validate_wording(wording: &str) -> Result<&str, String> {
    let wording = wording.trim();
    if wording.encode_utf16().count() > MAX_PREFERENCE_LENGTH {
        return Err("Keep your response preferences within 400 characters.".to_owned());
    }

    if wording
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err("Remove the control characters and try again.".to_owned());
    }

    Ok(wording)
}

fn read_preferences(connection: &Connection) -> Result<String, String> {
    let wording: String = connection
        .query_row(
            "SELECT wording FROM response_preferences WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?
        .unwrap_or_default();

    Ok(validate_wording(&wording)?.to_owned())
}

fn write_preferences(connection: &Connection, wording: &str) -> Result<String, String> {
    let wording = validate_wording(wording)?;
    connection
        .execute(
            "INSERT INTO response_preferences (id, wording) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET wording = excluded.wording",
            [wording],
        )
        .map_err(database_error)?;

    Ok(wording.to_owned())
}

#[tauri::command]
pub async fn load_response_preferences(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || read_preferences(&open_database(&app)?))
        .await
        .map_err(|_| "Could not finish loading response preferences.".to_owned())?
}

#[tauri::command]
pub async fn save_response_preferences(app: AppHandle, wording: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || write_preferences(&open_database(&app)?, &wording))
        .await
        .map_err(|_| "Could not finish saving response preferences.".to_owned())?
}

pub(crate) async fn load_chat_settings(
    app: AppHandle,
) -> Result<(ConnectionSettings, String), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let connection = open_database(&app)?;
        Ok((read_settings(&connection)?, read_preferences(&connection)?))
    })
    .await
    .map_err(|_| "Could not finish loading chat settings.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_preferences_can_be_edited_and_cleared() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE response_preferences (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    wording TEXT NOT NULL
                );",
            )
            .unwrap();

        assert_eq!(read_preferences(&connection).unwrap(), "");
        write_preferences(&connection, "  Prefer short bullet points.  ").unwrap();
        assert_eq!(
            read_preferences(&connection).unwrap(),
            "Prefer short bullet points."
        );

        assert!(write_preferences(&connection, &"x".repeat(401)).is_err());
        assert_eq!(
            read_preferences(&connection).unwrap(),
            "Prefer short bullet points."
        );

        write_preferences(&connection, "Prefer plain English.").unwrap();
        assert_eq!(
            read_preferences(&connection).unwrap(),
            "Prefer plain English."
        );
        write_preferences(&connection, " ").unwrap();
        assert_eq!(read_preferences(&connection).unwrap(), "");
    }
}
