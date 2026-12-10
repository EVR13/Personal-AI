import { invoke } from "@tauri-apps/api/core";
import { setupActivityNotifications } from "./activity-notifications";

type ActivityPattern = {
  app: string;
  days: number;
  minimum_minutes: number;
};

const ENABLED_KEY = "evr.activity-questions.enabled";
const DISMISSED_UNTIL_KEY = "evr.activity-questions.dismissed-until";
const CHECK_INTERVAL_MS = 5 * 60 * 1000;
const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

function describe(pattern: ActivityPattern): string {
  return `${pattern.app} was in the foreground for at least ${pattern.minimum_minutes} minutes on ${pattern.days} of the last 7 days.`;
}

export function setupActivityQuestions(openChat: () => void): void {
  const enabled = document.querySelector<HTMLInputElement>(
    "#activity-questions-enabled",
  );
  const settingStatus = document.querySelector<HTMLParagraphElement>(
    "#activity-questions-setting-status",
  );
  const card = document.querySelector<HTMLElement>("#activity-question");
  const heading = document.querySelector<HTMLHeadingElement>(
    "#activity-question-title",
  );
  const evidence = document.querySelector<HTMLParagraphElement>(
    "#activity-question-evidence",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#activity-question-status",
  );
  const draft = document.querySelector<HTMLButtonElement>(
    "#activity-question-draft",
  );
  const dismiss = document.querySelector<HTMLButtonElement>(
    "#activity-question-dismiss",
  );
  const composer = document.querySelector<HTMLTextAreaElement>("#chat-message");
  const note = document.querySelector<HTMLInputElement>("#chat-note");
  const assess = document.querySelector<HTMLInputElement>("#chat-assess");

  if (
    !enabled ||
    !settingStatus ||
    !card ||
    !heading ||
    !evidence ||
    !status ||
    !draft ||
    !dismiss ||
    !composer ||
    !note ||
    !assess
  ) {
    throw new Error("Activity questions are missing a required element.");
  }

  let dismissedUntil = 0;
  let preferenceWarning = "";
  let checkFailed = false;
  let revision = 0;
  let checking = false;
  let current: ActivityPattern | null = null;
  let openRequested = false;

  try {
    enabled.checked = localStorage.getItem(ENABLED_KEY) === "1";
    const storedUntil = Number(localStorage.getItem(DISMISSED_UNTIL_KEY));
    if (Number.isFinite(storedUntil)) dismissedUntil = storedUntil;
  } catch {
    enabled.checked = false;
    preferenceWarning = "Could not read saved activity question settings.";
  }

  const showSettingStatus = (): void => {
    settingStatus.textContent =
      preferenceWarning ||
      (checkFailed ? "Could not check saved activity. EVR will retry." : "");
  };

  const saveChoice = (key: string, value: string): void => {
    try {
      localStorage.setItem(key, value);
      preferenceWarning = "";
    } catch {
      preferenceWarning =
        "Could not save this choice. It applies to this launch.";
    }
    showSettingStatus();
  };

  const show = (pattern: ActivityPattern | null): void => {
    current = pattern;
    if (!pattern) {
      openRequested = false;
      const hadFocus = card.contains(document.activeElement);
      card.hidden = true;
      evidence.textContent = "";
      status.textContent = "";
      if (hadFocus) composer.focus();
      return;
    }

    card.hidden = false;
    const text = describe(pattern);
    if (evidence.textContent !== text) {
      evidence.textContent = text;
      status.textContent = "";
    }

    if (openRequested && !document.querySelector("dialog[open]")) {
      openRequested = false;
      openChat();
      heading.focus();
    }
  };

  const refresh = async (): Promise<void> => {
    if (!enabled.checked || Date.now() < dismissedUntil) {
      show(null);
      return;
    }
    if (checking || document.hidden || !document.hasFocus()) return;

    checking = true;
    const startedRevision = revision;
    try {
      const pattern = await invoke<ActivityPattern | null>(
        "load_activity_pattern",
      );
      if (startedRevision === revision) {
        checkFailed = false;
        showSettingStatus();
        if (!document.hidden && document.hasFocus()) show(pattern);
      }
    } catch {
      if (startedRevision === revision) {
        checkFailed = true;
        showSettingStatus();
      }
    } finally {
      checking = false;
      if (startedRevision !== revision) void refresh();
    }
  };

  const syncNotifications = setupActivityNotifications(() => {
    openRequested = true;
    void refresh();
  });

  enabled.addEventListener("change", () => {
    revision += 1;
    checkFailed = false;
    saveChoice(ENABLED_KEY, enabled.checked ? "1" : "0");
    syncNotifications(enabled.checked, dismissedUntil);
    void refresh();
  });

  draft.addEventListener("click", () => {
    if (!current) return;
    if (
      composer.readOnly ||
      composer.value ||
      note.value.trim() ||
      assess.checked
    ) {
      status.textContent = "Finish or clear your current draft first.";
      return;
    }

    composer.value = `${describe(current)} Ask me one question to find a recurring task you could help me simplify.`;
    status.textContent = "Draft ready. Edit it or send it when you’re ready.";
    composer.focus();
  });

  dismiss.addEventListener("click", () => {
    revision += 1;
    dismissedUntil = Date.now() + WEEK_MS;
    saveChoice(DISMISSED_UNTIL_KEY, String(dismissedUntil));
    syncNotifications(enabled.checked, dismissedUntil);
    show(null);
  });

  document.addEventListener(
    "close",
    (event) => {
      if (openRequested && event.target instanceof HTMLDialogElement) {
        void refresh();
      }
    },
    true,
  );

  window.addEventListener("focus", () => void refresh());
  window.setInterval(() => void refresh(), CHECK_INTERVAL_MS);
  showSettingStatus();
  syncNotifications(enabled.checked, dismissedUntil);
  void refresh();
}
