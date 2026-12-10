use std::{path::Path, time::Duration};

use rusqlite::{Connection, TransactionBehavior, params};
use tauri::{AppHandle, Manager};

use super::AppTotal;

const FILE_NAME: &str = "evr-app-activity.sqlite3";
const BUSY_TIMEOUT: Duration = Duration::from_millis(250);

fn db_error(error: rusqlite::Error) -> String {
    format!("Could not access saved app activity. {error}")
}

fn open_database(path: &Path) -> Result<Connection, String> {
    let mut connection = Connection::open(path).map_err(db_error)?;
    connection.busy_timeout(BUSY_TIMEOUT).map_err(db_error)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let version: i32 = transaction
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db_error)?;

    match version {
        0 => transaction
            .execute_batch(
                "CREATE TABLE daily_app_totals (
                    local_day TEXT NOT NULL,
                    app TEXT NOT NULL,
                    duration_ms INTEGER NOT NULL CHECK (duration_ms > 0),
                    PRIMARY KEY (local_day, app)
                );
                PRAGMA user_version = 1;",
            )
            .map_err(db_error)?,
        1 => {}
        _ => {
            return Err(format!(
                "EVR cannot open app activity database version {version}."
            ));
        }
    }

    transaction.commit().map_err(db_error)?;
    Ok(connection)
}

pub(super) fn open(app: &AppHandle) -> Result<Connection, String> {
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    open_database(&directory.join(FILE_NAME))
}

#[cfg(any(windows, test))]
pub(super) fn record(
    connection: &Connection,
    day: &str,
    app: &str,
    milliseconds: i64,
) -> Result<(), String> {
    if milliseconds == 0 {
        return Ok(());
    }

    connection
        .execute(
            "INSERT INTO daily_app_totals (local_day, app, duration_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (local_day, app) DO UPDATE SET
                duration_ms = daily_app_totals.duration_ms + excluded.duration_ms",
            params![day, app, milliseconds],
        )
        .map_err(db_error)?;
    Ok(())
}

fn read_day(path: &Path, day: &str) -> Result<Vec<AppTotal>, String> {
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(Vec::new());
    }

    let connection = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(db_error)?;
    connection.busy_timeout(BUSY_TIMEOUT).map_err(db_error)?;

    let mut statement = connection
        .prepare(
            "SELECT app, duration_ms / 1000 AS seconds
             FROM daily_app_totals
             WHERE local_day = ?1 AND duration_ms >= 1000
             ORDER BY seconds DESC, app",
        )
        .map_err(db_error)?;
    let rows = statement
        .query_map([day], |row| {
            Ok(AppTotal {
                app: row.get(0)?,
                seconds: row.get::<_, i64>(1)? as u64,
            })
        })
        .map_err(db_error)?;

    rows.collect::<Result<_, _>>().map_err(db_error)
}

pub(super) fn today(app: &AppHandle, day: &str) -> Result<Vec<AppTotal>, String> {
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    read_day(&directory.join(FILE_NAME), day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_time_accumulates_across_connections_and_keeps_dates_separate() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(FILE_NAME);
        let first_day = "2026-12-10";
        let next_day = "2026-12-11";

        assert!(read_day(&path, first_day).unwrap().is_empty());
        assert!(!path.exists());

        {
            let connection = open_database(&path).unwrap();
            record(&connection, first_day, "notepad.exe", 1_600).unwrap();
            record(&connection, first_day, "code.exe", 1_050).unwrap();
        }
        {
            let connection = open_database(&path).unwrap();
            record(&connection, first_day, "notepad.exe", 1_600).unwrap();
            record(&connection, next_day, "notepad.exe", 2_100).unwrap();
        }

        let first = read_day(&path, first_day).unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!((&*first[0].app, first[0].seconds), ("notepad.exe", 3));
        assert_eq!((&*first[1].app, first[1].seconds), ("code.exe", 1));

        let next = read_day(&path, next_day).unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!((&*next[0].app, next[0].seconds), ("notepad.exe", 2));
    }
}
