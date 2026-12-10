import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const NOTIFICATIONS_KEY = "evr.activity-questions.windows-notifications";

export function setupActivityNotifications(onOpenQuestion: () => void) {
  const checkbox = document.querySelector<HTMLInputElement>(
    "#activity-notifications-enabled",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#activity-notifications-status",
  );

  if (!checkbox || !status) {
    throw new Error(
      "Activity notification settings are missing a required element.",
    );
  }

  let questionsEnabled = false;
  let dismissedUntil = 0;
  let preferenceWarning = "";
  let listenersReady = false;
  let revision = 0;
  let pending = Promise.resolve();

  try {
    checkbox.checked = localStorage.getItem(NOTIFICATIONS_KEY) === "1";
  } catch {
    checkbox.checked = false;
    preferenceWarning = "Could not read the saved Windows notification choice.";
  }

  const synchronize = (): void => {
    if (!listenersReady) return;

    const requested = ++revision;
    checkbox.disabled = true;
    status.textContent = "Checking Windows notifications…";

    pending = pending.then(async () => {
      if (requested !== revision) return;

      try {
        const available = await invoke<boolean>("sync_activity_notifications", {
          enabled: questionsEnabled && checkbox.checked,
          dismissedUntil,
        });

        if (requested !== revision) return;
        checkbox.disabled = !available || !questionsEnabled;
        status.textContent = available
          ? preferenceWarning
          : "Activity banners are unavailable in this session.";
      } catch {
        if (requested !== revision) return;
        checkbox.disabled = !questionsEnabled;
        status.textContent =
          "Could not update the tray notification setting. Try changing it again.";
      }
    });
  };

  checkbox.addEventListener("change", () => {
    try {
      localStorage.setItem(NOTIFICATIONS_KEY, checkbox.checked ? "1" : "0");
      preferenceWarning = "";
    } catch {
      preferenceWarning =
        "Could not save this choice. It applies to this launch.";
    }
    synchronize();
  });

  void Promise.all([
    listen("evr-activity-notifications-ready", synchronize),
    listen("evr-open-activity-question", () => {
      if (questionsEnabled && checkbox.checked) onOpenQuestion();
    }),
  ]).then(
    () => {
      listenersReady = true;
      synchronize();
    },
    () => {
      status.textContent =
        "Could not connect to Windows activity notifications.";
    },
  );

  return (enabled: boolean, until: number): void => {
    questionsEnabled = enabled;
    dismissedUntil = Number.isSafeInteger(until) && until >= 0 ? until : 0;
    synchronize();
  };
}
