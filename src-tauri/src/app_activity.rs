use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::State;
#[cfg(windows)]
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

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
}

#[derive(Default)]
struct ActivitySession {
    mode: TrackingMode,
    revision: u64,
    previous: Option<(String, Instant)>,
    totals: BTreeMap<String, Duration>,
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
    fn sample(&mut self, revision: u64, app: Option<String>, now: Instant) {
        if self.mode != TrackingMode::Tracking || self.revision != revision {
            return;
        }

        let previous = self.previous.take();
        let Some(app) = app else {
            return;
        };

        if let Some((previous_app, previous_time)) = previous
            && previous_app == app
        {
            let elapsed = now.saturating_duration_since(previous_time);
            if elapsed <= MAX_SAMPLE_GAP {
                *self.totals.entry(app.clone()).or_default() += elapsed;
            }
        }

        self.previous = Some((app, now));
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

    fn set_tracking(&self, tracking: bool) -> Result<ActivitySnapshot, String> {
        if tracking && !cfg!(windows) {
            return Err("Foreground app tracking is available on Windows.".to_owned());
        }

        let mut session = self.lock()?;
        if session.set_tracking(tracking) {
            self.changed.notify_one();
        }
        Ok(session.snapshot())
    }
}

#[tauri::command]
pub(crate) fn load_app_activity(
    activity: State<'_, AppActivity>,
) -> Result<ActivitySnapshot, String> {
    Ok(activity.lock()?.snapshot())
}

#[tauri::command]
pub(crate) fn set_app_activity_tracking(
    activity: State<'_, AppActivity>,
    tracking: bool,
) -> Result<ActivitySnapshot, String> {
    activity.set_tracking(tracking)
}

#[cfg(windows)]
pub(crate) fn pause_from_tray(app: &AppHandle) {
    let result = app
        .state::<AppActivity>()
        .set_tracking(false)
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

            let app_name = foreground_app();
            {
                let Ok(mut session) = activity.lock() else {
                    return;
                };
                session.sample(revision, app_name, Instant::now());
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {},
                _ = activity.changed.notified() => {},
            }
        }
    });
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

    #[test]
    fn counts_only_short_intervals_between_matching_samples() {
        let mut session = ActivitySession::default();
        let start = Instant::now();
        session.sample(0, Some("notepad.exe".to_owned()), start);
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
            session.sample(
                revision,
                app.map(str::to_owned),
                start + Duration::from_secs(seconds),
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
        session.sample(old_revision, Some("notepad.exe".to_owned()), start);

        session.set_tracking(false);
        session.sample(
            old_revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(2),
        );
        assert!(session.totals.is_empty());

        session.set_tracking(true);
        let revision = session.revision;
        session.sample(
            revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(3),
        );
        assert!(session.totals.is_empty());

        session.sample(
            revision,
            Some("notepad.exe".to_owned()),
            start + Duration::from_secs(5),
        );
        assert_eq!(session.totals["notepad.exe"].as_secs(), 2);
    }
}
