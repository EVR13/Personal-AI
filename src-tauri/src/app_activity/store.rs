use std::{path::Path, time::Duration};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use tauri::{AppHandle, Manager};

use super::{ActivityPattern, AppTotal};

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

fn open_read_only(path: &Path) -> Result<Option<Connection>, String> {
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(None);
    }

    let connection = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(db_error)?;
    connection.busy_timeout(BUSY_TIMEOUT).map_err(db_error)?;
    Ok(Some(connection))
}

fn read_day(path: &Path, day: &str) -> Result<Vec<AppTotal>, String> {
    let Some(connection) = open_read_only(path)? else {
        return Ok(Vec::new());
    };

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

pub(super) fn recent_pattern(
    app: &AppHandle,
    day: &str,
) -> Result<Option<ActivityPattern>, String> {
    let directory = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    read_recent_pattern(&directory.join(FILE_NAME), day)
}

fn read_recent_pattern(path: &Path, day: &str) -> Result<Option<ActivityPattern>, String> {
    const MINIMUM_MINUTES: u32 = 20;
    let Some(connection) = open_read_only(path)? else {
        return Ok(None);
    };

    connection
        .query_row(
            "SELECT app, COUNT(*) AS days
             FROM daily_app_totals
             WHERE local_day BETWEEN date(?1, '-6 days') AND ?1
               AND duration_ms >= ?2 AND app != 'evr-v2.exe'
             GROUP BY app
             HAVING COUNT(*) >= 3
             ORDER BY days DESC, SUM(duration_ms) DESC, app ASC
             LIMIT 1",
            params![day, i64::from(MINIMUM_MINUTES) * 60_000],
            |row| {
                Ok(ActivityPattern {
                    app: row.get(0)?,
                    days: row.get(1)?,
                    minimum_minutes: MINIMUM_MINUTES,
                })
            },
        )
        .optional()
        .map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_requires_three_qualifying_dates_in_the_local_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(FILE_NAME);
        let today = "2026-12-10";
        let threshold = 20 * 60_000;

        assert!(read_recent_pattern(&path, today).unwrap().is_none());
        assert!(!path.exists());

        let connection = open_database(&path).unwrap();
        for day in ["2026-12-03", "2026-12-04", "2026-12-06", "2026-12-11"] {
            record(&connection, day, "writer.exe", threshold).unwrap();
        }
        record(&connection, today, "writer.exe", threshold - 1).unwrap();
        for day in ["2026-12-04", "2026-12-06", "2026-12-10"] {
            record(&connection, day, "evr-v2.exe", threshold).unwrap();
        }
        assert!(read_recent_pattern(&path, today).unwrap().is_none());

        record(&connection, today, "writer.exe", 1).unwrap();
        let result = read_recent_pattern(&path, today).unwrap().unwrap();
        assert_eq!(result.app, "writer.exe");
        assert_eq!(result.days, 3);
        assert_eq!(result.minimum_minutes, 20);

        for day in ["2026-12-05", "2026-12-07", "2026-12-08"] {
            record(&connection, day, "editor.exe", threshold + 1).unwrap();
        }
        let result = read_recent_pattern(&path, today).unwrap().unwrap();
        assert_eq!(result.app, "editor.exe");
        assert_eq!(result.days, 3);
    }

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
