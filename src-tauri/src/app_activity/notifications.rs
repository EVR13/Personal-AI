use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Preferences {
    enabled: bool,
    dismissed_until: u64,
}

#[cfg(any(windows, test))]
impl Preferences {
    fn allows(self, now: u64) -> bool {
        self.enabled && self.dismissed_until <= now
    }
}

#[derive(Default)]
pub(crate) struct ActivityNotifications {
    preferences: Mutex<Preferences>,
    available: AtomicBool,
    changed: Notify,
}

impl ActivityNotifications {
    fn preferences(&self) -> Result<MutexGuard<'_, Preferences>, String> {
        self.preferences
            .lock()
            .map_err(|_| "Could not access EVR activity notification settings.".to_owned())
    }
}

#[tauri::command]
pub(crate) async fn sync_activity_notifications(
    app: AppHandle,
    enabled: bool,
    dismissed_until: u64,
) -> Result<bool, String> {
    let state = app.state::<ActivityNotifications>();
    if !state.available.load(Ordering::Acquire) {
        return Ok(false);
    }

    let mut current = state.preferences()?;
    let updated = Preferences {
        enabled,
        dismissed_until,
    };

    if *current != updated {
        *current = updated;
        state.changed.notify_one();
    }
    Ok(true)
}

pub(crate) fn available(app: &AppHandle) -> bool {
    app.state::<ActivityNotifications>()
        .available
        .load(Ordering::Acquire)
}

#[cfg(windows)]
pub(crate) use native::{hidden_to_tray, start, wake};

#[cfg(windows)]
mod native {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use tauri::Emitter;

    use super::super::{local_day, store};
    use super::*;
    use crate::windows_notifications;

    const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
    const COOLDOWN_MS: u64 = 7 * 24 * 60 * 60 * 1_000;

    pub(crate) fn start(app: &AppHandle) {
        let state = app.state::<ActivityNotifications>();
        if state.available.swap(true, Ordering::AcqRel) {
            return;
        }

        if let Err(error) = app.emit("evr-activity-notifications-ready", ()) {
            eprintln!("Could not announce EVR activity notifications. {error}");
        }

        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = app.state::<ActivityNotifications>();

            loop {
                let worker_app = app.clone();
                let result = tauri::async_runtime::spawn_blocking(move || {
                    let activity_result = request_if_due(&worker_app);

                    if let Err(error) =
                        crate::memory::graphify_notifications::request_if_due(&worker_app)
                    {
                        eprintln!("Could not check for an EVR Graphify banner. {error}");
                    }

                    activity_result
                })
                .await;

                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        eprintln!("Could not check for an EVR activity banner. {error}");
                    }
                    Err(error) => {
                        eprintln!("Could not run the EVR activity banner worker. {error}");
                    }
                }

                tokio::select! {
                    _ = tokio::time::sleep(CHECK_INTERVAL) => {},
                    _ = state.changed.notified() => {},
                }
            }
        });
    }

    pub(crate) fn wake(app: &AppHandle) {
        app.state::<ActivityNotifications>().changed.notify_one();
    }

    pub(crate) fn hidden_to_tray(app: &AppHandle) -> Result<bool, String> {
        let Some(window) = app.get_webview_window("main") else {
            return Ok(false);
        };

        window
            .is_visible()
            .map(|visible| !visible)
            .map_err(|error| error.to_string())
    }

    fn request_if_due(app: &AppHandle) -> Result<(), String> {
        let state = app.state::<ActivityNotifications>();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as u64;

        let allowed = state.preferences()?.allows(now);
        if !allowed || !hidden_to_tray(app)? {
            return Ok(());
        }

        let path = app
            .path()
            .app_local_data_dir()
            .map_err(|error| error.to_string())?
            .join("evr-activity-toast-after.txt");

        if read_next(&path).map_err(|error| error.to_string())? > now {
            return Ok(());
        }

        let Some(day) = local_day() else {
            return Ok(());
        };
        if store::recent_pattern(app, &day)?.is_none() {
            return Ok(());
        }

        // Hold the preference lock through the request so disable and send stay ordered.
        let preferences = state.preferences()?;
        if !preferences.allows(now) || !hidden_to_tray(app)? {
            return Ok(());
        }

        save_next(&path, now + COOLDOWN_MS).map_err(|error| error.to_string())?;
        windows_notifications::send_activity_question(app).map_err(|error| error.to_string())
    }
}

#[cfg(any(windows, test))]
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[cfg(any(windows, test))]
fn read_next(path: &Path) -> io::Result<u64> {
    match fs::read_to_string(path) {
        Ok(text) => text
            .trim()
            .parse::<u64>()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

#[cfg(any(windows, test))]
fn save_next(path: &Path, next: u64) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing EVR app data directory."))?;

    let mut pending = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(pending, "{next}")?;
    pending.as_file().sync_all()?;
    pending.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_requires_opt_in_and_an_expired_dismissal() {
        assert!(!Preferences::default().allows(10));

        let preferences = Preferences {
            enabled: true,
            dismissed_until: 100,
        };

        assert!(!preferences.allows(99));
        assert!(preferences.allows(100));
    }

    #[test]
    fn the_next_notification_time_is_read_from_disk() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("evr-activity-toast-after.txt");

        assert_eq!(read_next(&path).unwrap(), 0);
        assert!(!path.exists());

        save_next(&path, 1_200).unwrap();
        assert_eq!(read_next(&path).unwrap(), 1_200);

        save_next(&path, 2_400).unwrap();
        assert_eq!(read_next(&path).unwrap(), 2_400);
    }
}
