use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_notification::NotificationExt;

use crate::desktop_tray;

const TEST_NOTIFICATION_ID: i32 = 1;
const ACTIVITY_NOTIFICATION_ID: i32 = 2;
const GRAPHIFY_NOTIFICATION_ID: i32 = 3;

pub(crate) fn register_activation(app: &AppHandle) -> tauri_plugin_notification::Result<()> {
    let handle = app.clone();

    app.notification().on_action(move |action| {
        let Some(id) = action.notification().map(|notice| notice.id()) else {
            return;
        };
        if action.action_id() != "tap"
            || !matches!(
                id,
                TEST_NOTIFICATION_ID | ACTIVITY_NOTIFICATION_ID | GRAPHIFY_NOTIFICATION_ID
            )
        {
            return;
        }

        let handle_to_open = handle.clone();
        if let Err(error) = handle.run_on_main_thread(move || {
            desktop_tray::reopen(&handle_to_open);
            if id == ACTIVITY_NOTIFICATION_ID
                && let Err(error) = handle_to_open.emit_to("main", "evr-open-activity-question", ())
            {
                eprintln!("EVR could not open the activity question. {error}");
            }
        }) {
            eprintln!("EVR could not reopen from the notification. {error}");
        }
    })
}

pub(crate) fn send_activity_question(app: &AppHandle) -> tauri_plugin_notification::Result<()> {
    app.notification()
        .builder()
        .id(ACTIVITY_NOTIFICATION_ID)
        .title("EVR has a question")
        .body("Open EVR to review it in Chat.")
        .show()
}

pub(crate) fn send_graphify_rebuild(app: &AppHandle) -> tauri_plugin_notification::Result<()> {
    app.notification()
        .builder()
        .id(GRAPHIFY_NOTIFICATION_ID)
        .title("EVR suggests a Graphify rebuild")
        .body("Open EVR to review the suggested rebuild.")
        .show()
}

pub(crate) fn send_test(app: &AppHandle) {
    let result = app
        .notification()
        .builder()
        .id(TEST_NOTIFICATION_ID)
        .title("EVR test notification")
        .body("Select this banner to reopen EVR.")
        .show();

    if let Err(error) = result {
        app.dialog()
            .message(format!(
                "EVR could not request the test notification. {error}"
            ))
            .title("EVR notifications")
            .kind(MessageDialogKind::Error)
            .show(|_| {});
    }
}
