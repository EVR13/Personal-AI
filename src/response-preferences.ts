import { invoke } from "@tauri-apps/api/core";
import { focusSettingsControl } from "./settings-navigation";

export function setupResponsePreferences(): (draft: string) => string | null {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const form = document.querySelector<HTMLFormElement>(
    "#response-preferences-form",
  );
  const fields = document.querySelector<HTMLFieldSetElement>(
    "#response-preferences-fields",
  );
  const wording = document.querySelector<HTMLTextAreaElement>(
    "#response-preferences-wording",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#response-preferences-status",
  );
  const retry = document.querySelector<HTMLButtonElement>(
    "#response-preferences-retry",
  );

  if (!dialog || !form || !fields || !wording || !status || !retry) {
    throw new Error("Response preferences are missing a required element.");
  }

  let loaded = false;

  const load = async (): Promise<void> => {
    fields.disabled = true;
    retry.hidden = true;
    status.textContent = "Loading response preferences…";

    try {
      wording.value = await invoke<string>("load_response_preferences");
      loaded = true;
      status.textContent = wording.value
        ? "Saved preferences are active."
        : "Using the model’s defaults.";
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not load response preferences.";
      retry.hidden = false;
    } finally {
      fields.disabled = !loaded;
    }
  };

  retry.addEventListener("click", () => void load());

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (fields.disabled) {
      return;
    }

    const draft = wording.value;
    fields.disabled = true;
    status.textContent = "Saving response preferences…";

    try {
      wording.value = await invoke<string>("save_response_preferences", {
        wording: draft,
      });
      status.textContent = wording.value
        ? "Preferences saved for future replies."
        : "Preferences cleared. Using the model’s defaults.";
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not save response preferences.";
    } finally {
      fields.disabled = false;
      if (dialog.open && document.activeElement === document.body) {
        wording.focus();
      }
    }
  });

  void load();

  return (draft) => {
    const proposed = draft.trim();
    if (!proposed) {
      return "Enter the preference you want to review.";
    }
    if (!loaded || fields.disabled) {
      return "Response preferences are busy or unavailable. Check Settings and try again.";
    }

    const current = wording.value.trim();
    if (!`\n${current}\n`.includes(`\n${proposed}\n`)) {
      wording.value = current ? `${current}\n${proposed}` : proposed;
    }

    status.textContent =
      wording.value.length > wording.maxLength
        ? "Shorten the draft to 400 characters before saving."
        : "Review the draft and save it to apply it to future replies.";

    focusSettingsControl(wording);
    return null;
  };
}
