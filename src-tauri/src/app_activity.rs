use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde::Serialize;
#[cfg(windows)]
use tauri::Emitter;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

pub(crate) mod notifications;
mod store;

#[cfg(any(windows, test))]
const MAX_SAMPLE_GAP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum TrackingMode {
    #[default]
    Off,
    Tracking,
    Paused,
}

#[derive(Serialize)]
struct AppTotal {
    app: String,
    seconds: u64,
}

#[derive(Serialize)]
pub(crate) struct ActivitySnapshot {
    available: bool,
    mode: TrackingMode,
    totals: Vec<AppTotal>,
    daily_totals: Option<Vec<AppTotal>>,
    daily_warning: Option<String>,
    save_daily: bool,
}

#[derive(Default)]
struct ActivitySession {
    mode: TrackingMode,
    revision: u64,
    previous: Option<(String, Instant, String)>,
    totals: BTreeMap<String, Duration>,
    daily_store: Option<rusqlite::Connection>,
    daily_warning: Option<String>,
}

impl ActivitySession {
    fn set_tracking(&mut self, tracking: bool) -> bool {
        let mode = if tracking {
            TrackingMode::Tracking
        } else if self.mode == TrackingMode::Tracking {
            TrackingMode::Paused
        } else {
            self.mode
        };

        if self.mode == mode {
            return false;
        }

        self.mode = mode;
        self.revision += 1;
        self.previous = None;
        true
    }

    #[cfg(any(windows, test))]
    fn sample(
        &mut self,
        revision: u64,
        app: Option<String>,
        now: Instant,
        day: &str,
    ) -> Option<(String, Duration)> {
        if self.mode != TrackingMode::Tracking || self.revision != revision {
            return None;
        }

        let previous = self.previous.take();
        let app = app?;
        self.previous = Some((app.clone(), now, day.to_owned()));

        let (previous_app, previous_time, previous_day) = previous?;
        let elapsed = now.saturating_duration_since(previous_time);
        if previous_app != app || elapsed > MAX_SAMPLE_GAP {
            return None;
        }

        *self.totals.entry(app.clone()).or_default() += elapsed;
        (previous_day == day).then_some((app, elapsed))
    }

    fn snapshot(&self) -> ActivitySnapshot {
        let mut totals: Vec<_> = self
            .totals
            .iter()
            .filter_map(|(app, duration)| {
                let seconds = duration.as_secs();
                (seconds > 0).then(|| AppTotal {
                    app: app.clone(),
                    seconds,
                })
            })
            .collect();

        totals.sort_by(|first, second| {
            second
                .seconds
                .cmp(&first.seconds)
                .then_with(|| first.app.cmp(&second.app))
        });

        ActivitySnapshot {
            available: cfg!(windows),
            mode: self.mode,
            totals,
            daily_totals: None,
            daily_warning: self.daily_warning.clone(),
            save_daily: self.daily_store.is_some() || self.daily_warning.is_some(),
        }
    }
}

#[derive(Default)]
pub(crate) struct AppActivity {
    session: Mutex<ActivitySession>,
    changed: Notify,
}

impl AppActivity {
    fn lock(&self) -> Result<MutexGuard<'_, ActivitySession>, String> {
        self.session
            .lock()
            .map_err(|_| "EVR could not access the app activity session.".to_owned())
    }

    fn set_tracking(
        &self,
        app: &AppHandle,
        tracking: bool,
        save_daily: bool,
    ) -> Result<(), String> {
        if tracking && !cfg!(windows) {
            return Err("Foreground app tracking is available on Windows.".to_owned());
        }

        let mut session = self.lock()?;
        if tracking && session.mode != TrackingMode::Tracking {
            session.daily_store = if save_daily {
                Some(store::open(app)?)
            } else {
                None
            };
            session.daily_warning = None;
        }

        if session.set_tracking(tracking) {
            if !tracking {
                session.daily_store = None;
            }
            self.changed.notify_one();
        }
        Ok(())
    }

    fn snapshot(&self, app: &AppHandle) -> Result<ActivitySnapshot, String> {
        let mut snapshot = self.lock()?.snapshot();
        if let Some(day) = local_day() {
            match store::today(app, &day) {
                Ok(totals) => snapshot.daily_totals = Some(totals),
                Err(error) => {
                    snapshot.daily_warning.get_or_insert(error);
                }
            }
        }
        Ok(snapshot)
    }
}

#[derive(Serialize)]
pub(crate) struct ActivityPattern {
    app: String,
    days: u32,
    minimum_minutes: u32,
}

#[tauri::command]
pub(crate) async fn load_activity_pattern(
    app: AppHandle,
) -> Result<Option<ActivityPattern>, String> {
    let Some(day) = local_day() else {
        return Ok(None);
    };

    tauri::async_runtime::spawn_blocking(move || store::recent_pattern(&app, &day))
        .await
        .map_err(|error| format!("Could not check for a recurring app pattern. {error}"))?
}

#[tauri::command]
pub(crate) async fn load_app_activity(app: AppHandle) -> Result<ActivitySnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppActivity>().snapshot(&app))
        .await
        .map_err(|error| format!("Could not load foreground activity. {error}"))?
}

#[tauri::command]
pub(crate) async fn set_app_activity_tracking(
    app: AppHandle,
    tracking: bool,
    save_daily: bool,
) -> Result<ActivitySnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let activity = app.state::<AppActivity>();
        activity.set_tracking(&app, tracking, save_daily)?;
        activity.snapshot(&app)
    })
    .await
    .map_err(|error| format!("Could not update foreground activity. {error}"))?
}

#[cfg(windows)]
pub(crate) fn pause_from_tray(app: &AppHandle) {
    let result = app
        .state::<AppActivity>()
        .set_tracking(app, false, false)
        .and_then(|_| {
            app.emit("evr-app-activity-changed", ())
                .map_err(|error| error.to_string())
        });

    if let Err(error) = result {
        eprintln!("Could not update EVR app activity from the tray. {error}");
    }
}

#[cfg(windows)]
pub(crate) fn start_sampler(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let activity = app.state::<AppActivity>();

        loop {
            let revision = {
                let Ok(session) = activity.lock() else {
                    return;
                };
                (session.mode == TrackingMode::Tracking).then_some(session.revision)
            };

            let Some(revision) = revision else {
                activity.changed.notified().await;
                continue;
            };

            let sample_app = app.clone();
            let saved = tauri::async_runtime::spawn_blocking(move || {
                let name = foreground_app();
                let now = Instant::now();
                let Some(day) = local_day() else {
                    return Ok(false);
                };
                let activity = sample_app.state::<AppActivity>();
                let mut session = activity.lock()?;
                if let Some((name, elapsed)) = session.sample(revision, name, now, &day)
                    && let Some(connection) = &session.daily_store
                    && let Err(error) =
                        store::record(connection, &day, &name, elapsed.as_millis() as i64)
                {
                    session.daily_store = None;
                    session.daily_warning = Some(format!(
                        "Daily saving stopped. Pause and resume to retry. {error}"
                    ));
                    return Ok(true);
                }
                Ok::<_, String>(false)
            })
            .await;

            match saved {
                Ok(Ok(true)) => {
                    if let Err(error) = app.emit("evr-app-activity-changed", ()) {
                        eprintln!("Could not update EVR app activity. {error}");
                    }
                }
                Ok(Ok(false)) => {}
                Ok(Err(error)) => {
                    eprintln!("Could not sample EVR app activity. {error}");
                    return;
                }
                Err(error) => {
                    eprintln!("Could not run the EVR app activity worker. {error}");
                    return;
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {},
                _ = activity.changed.notified() => {},
            }
        }
    });
}

#[cfg(windows)]
fn local_day() -> Option<String> {
    use windows::Win32::System::SystemInformation::GetLocalTime;

    let now = unsafe { GetLocalTime() };
    Some(format!(
        "{:04}-{:02}-{:02}",
        now.wYear, now.wMonth, now.wDay
    ))
}

#[cfg(not(windows))]
fn local_day() -> Option<String> {
    None
}

#[cfg(windows)]
fn foreground_app() -> Option<String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::Path};

    use windows::{
        Win32::{
            System::Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
        core::{Owned, PWSTR},
    };

    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }

    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if thread == 0 || pid == 0 {
        return None;
    }

    let process =
        unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?) };
    let mut image = [0_u16; 32_768];
    let mut length = image.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;

    if unsafe { GetForegroundWindow() } != window {
        return None;
    }

    let path = OsString::from_wide(image.get(..length as usize)?);
    let name = Path::new(&path)
        .file_name()?
        .to_string_lossy()
        .to_lowercase();
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-12-10";

    #[test]
    fn counts_only_short_intervals_between_matching_samples() {
        let mut session = ActivitySession::default();
        let start = Instant::now();
        assert!(
            session
                .sample(0, Some("notepad.exe".to_owned()), start, DAY)
                .is_none()
        );
        assert!(session.previous.is_none());

        session.set_tracking(true);
        let revision = session.revision;
        for (seconds, app) in [
            (0, Some("notepad.exe")),
            (2, Some("notepad.exe")),
            (4, Some("code.exe")),
            (6, None),
            (8, Some("code.exe")),
            (30, Some("code.exe")),
            (32, Some("code.exe")),
        ] {
            let _ = session.sample(
                revision,
                app.map(str::to_owned),
                start + Duration::from_secs(seconds),
                DAY,
            );
        }

        assert_eq!(session.totals["notepad.exe"].as_secs(), 2);
        assert_eq!(session.totals["code.exe"].as_secs(), 2);
    }

    #[test]
    fn pause_and_resume_discard_pending_samples_and_paused_time() {
        let mut session = ActivitySession::default();
        let start = Instant::now();
        session.set_tracking(true);
        let old_revision = session.revision;
        let _ = session.sample(old_revision, Some("notepad.exe".to_owned()), start, DAY);

        session.set_tracking(false);
        let _ = session.sample(
            old_revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(2),
            DAY,
        );
        assert!(session.totals.is_empty());

        session.set_tracking(true);
        let revision = session.revision;
        let _ = session.sample(
            revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(3),
            DAY,
        );
        assert!(session.totals.is_empty());

        let _ = session.sample(
            revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(5),
            DAY,
        );
        assert_eq!(session.totals["notepad.exe"].as_secs(), 2);
    }

    #[test]
    fn an_interval_across_midnight_counts_only_in_the_session() {
        let mut session = ActivitySession::default();
        let start = Instant::now();
        session.set_tracking(true);
        let revision = session.revision;
        let next_day = "2026-12-11";

        assert!(
            session
                .sample(revision, Some("code.exe".to_owned()), start, DAY)
                .is_none()
        );
        assert!(
            session
                .sample(
                    revision,
                    Some("code.exe".to_owned()),
                    start + Duration::from_secs(2),
                    next_day,
                )
                .is_none()
        );
        assert_eq!(session.totals["code.exe"].as_secs(), 2);
        assert_eq!(
            session.sample(
                revision,
                Some("code.exe".to_owned()),
                start + Duration::from_secs(4),
                next_day,
            ),
            Some(("code.exe".to_owned(), Duration::from_secs(2)))
        );
    }
}
