use tauri::{
    App, AppHandle, Manager, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const MAIN_WINDOW: &str = "main";
const OPEN_EVR: &str = "evr-tray-open";
const QUIT_EVR: &str = "evr-tray-quit";

pub(crate) fn reopen(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };

    if let Err(error) = window
        .show()
        .and_then(|()| window.unminimize())
        .and_then(|()| window.set_focus())
    {
        eprintln!("EVR could not restore its main window. {error}");
    }
}

pub(crate) fn install(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let main = app
        .get_webview_window(MAIN_WINDOW)
        .ok_or_else(|| std::io::Error::other("EVR's main window is unavailable."))?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| std::io::Error::other("EVR's window icon is unavailable."))?;

    let open = MenuItem::with_id(app, OPEN_EVR, "Open EVR", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT_EVR, "Quit EVR", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;

    TrayIconBuilder::with_id("evr-tray")
        .icon(icon)
        .tooltip("EVR")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN_EVR => reopen(app),
            QUIT_EVR => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reopen(tray.app_handle());
            }
        })
        .build(app)?;

    // Hide on close only after the tray is available as a way back.
    let window = main.clone();
    main.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            match window.hide() {
                Ok(()) => api.prevent_close(),
                Err(error) => eprintln!("EVR could not hide its main window. {error}"),
            }
        }
    });

    Ok(())
}
