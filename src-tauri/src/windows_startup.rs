#[derive(serde::Serialize)]
pub(crate) struct StartupRegistration {
    registered: bool,
    needs_update: bool,
}

#[tauri::command]
pub(crate) fn load_windows_startup() -> Result<Option<StartupRegistration>, String> {
    #[cfg(windows)]
    if !tauri::is_dev() {
        return platform::read_registration()
            .map(Some)
            .map_err(|error| format!("Could not read Windows startup registration. {error}"));
    }

    Ok(None)
}

#[tauri::command]
pub(crate) fn set_windows_startup(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    if !tauri::is_dev() {
        return platform::write_registration(enabled)
            .map_err(|error| format!("Could not save Windows startup registration. {error}"));
    }

    let _ = enabled;
    Err("Use the installed Windows app to change startup registration.".to_owned())
}

#[cfg(windows)]
pub(crate) use platform::configure;

#[cfg(windows)]
mod platform {
    use std::{
        ffi::{OsStr, OsString},
        io::{self, ErrorKind},
        os::windows::ffi::OsStrExt,
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    use tauri::{Builder, Context, Manager, Wry};
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
    };

    use super::StartupRegistration;
    use crate::{app_activity, desktop_tray};

    const STARTUP_FLAG: &str = "--evr-startup";
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "com.evr13.evr";

    fn sign_in_launch(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> bool {
        args.into_iter()
            .skip(1)
            .any(|arg| arg.as_ref() == OsStr::new(STARTUP_FLAG))
    }

    fn launch_command(executable: &Path) -> OsString {
        let mut command = OsString::from("\"");
        command.push(executable.as_os_str());
        command.push("\" ");
        command.push(STARTUP_FLAG);
        command
    }

    fn ignore_missing<T>(result: io::Result<T>) -> io::Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn read_registration() -> io::Result<StartupRegistration> {
        let entry = ignore_missing(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags(RUN_KEY, KEY_QUERY_VALUE)
                .and_then(|key| key.get_value::<OsString, _>(RUN_VALUE)),
        )?;

        let needs_update = match &entry {
            Some(value) => value != &launch_command(&std::env::current_exe()?),
            None => false,
        };

        Ok(StartupRegistration {
            registered: entry.is_some(),
            needs_update,
        })
    }

    pub(super) fn write_registration(enabled: bool) -> io::Result<()> {
        let user = RegKey::predef(HKEY_CURRENT_USER);

        if enabled {
            let command = launch_command(&std::env::current_exe()?);
            if command.encode_wide().count() > 260 {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    "The EVR installation path is too long for Windows startup.",
                ));
            }

            let (key, _) = user.create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
            key.set_value(RUN_VALUE, &command)?;
        } else {
            ignore_missing(
                user.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
                    .and_then(|key| key.delete_value(RUN_VALUE)),
            )?;
        }

        Ok(())
    }

    pub(crate) fn configure(
        builder: Builder<Wry>,
        mut context: Context<Wry>,
    ) -> (Builder<Wry>, Context<Wry>) {
        let starts_in_tray = sign_in_launch(std::env::args_os());
        if starts_in_tray {
            if let Some(main) = context
                .config_mut()
                .app
                .windows
                .iter_mut()
                .find(|window| window.label == "main")
            {
                main.visible = false;
            }
        }

        // Remember a manual launch that arrives while the main window is being created.
        let open_requested = Arc::new(AtomicBool::new(false));
        let builder = if tauri::is_dev() {
            builder
        } else {
            let open_requested = Arc::clone(&open_requested);
            builder
                .plugin(tauri_plugin_single_instance::init(
                    move |app, args, _cwd| {
                        if !sign_in_launch(args) {
                            open_requested.store(true, Ordering::Relaxed);
                            desktop_tray::reopen(app);
                        }
                    },
                ))
                .plugin(tauri_plugin_notification::init())
        };

        let builder = builder.setup(move |app| {
            app_activity::start_sampler(app.handle());
            let tray_ready = match desktop_tray::install(app) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("EVR could not set up the Windows tray. {error}");
                    false
                }
            };

            if starts_in_tray && (!tray_ready || open_requested.load(Ordering::Relaxed)) {
                let main = app
                    .get_webview_window("main")
                    .ok_or(tauri::Error::WindowNotFound)?;
                main.show()?;
                if let Err(error) = main.set_focus() {
                    eprintln!("EVR could not focus its main window. {error}");
                }
            }

            Ok(())
        });

        (builder, context)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn startup_flag_must_be_an_exact_argument_after_the_executable() {
            assert!(sign_in_launch(["evr-v2.exe", "--evr-startup"]));
            assert!(!sign_in_launch(["evr-v2.exe", "--evr-startup-extra"]));
            assert!(!sign_in_launch(["--evr-startup"]));
            assert!(!sign_in_launch(["evr-v2.exe"]));
        }

        #[test]
        fn startup_command_quotes_the_executable_and_adds_the_fixed_flag() {
            let executable = Path::new(r"C:\Program Files\EVR\evr-v2.exe");
            assert_eq!(
                launch_command(executable),
                OsString::from(r#""C:\Program Files\EVR\evr-v2.exe" --evr-startup"#),
            );
        }
    }
}
