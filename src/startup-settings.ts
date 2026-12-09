import { invoke } from "@tauri-apps/api/core";

type StartupRegistration = {
  registered: boolean;
  needs_update: boolean;
};

export function setupStartupSettings(): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const checkbox = document.querySelector<HTMLInputElement>("#windows-startup");
  const status = document.querySelector<HTMLParagraphElement>(
    "#windows-startup-status",
  );

  if (!dialog || !checkbox || !status) {
    throw new Error("Windows startup settings are missing a required element.");
  }

  let busy = false;

  const synchronize = async (enabled?: boolean): Promise<void> => {
    if (busy) {
      return;
    }

    busy = true;
    const hadFocus = document.activeElement === checkbox;
    checkbox.disabled = true;
    status.textContent =
      enabled === undefined ? "Checking startup…" : "Saving startup setting…";

    let saveError = "";
    try {
      if (enabled !== undefined) {
        await invoke("set_windows_startup", { enabled });
      }
    } catch (error: unknown) {
      saveError =
        typeof error === "string"
          ? error
          : "Could not save the startup setting.";
    }

    try {
      const registration = await invoke<StartupRegistration | null>(
        "load_windows_startup",
      );
      checkbox.checked = registration?.registered ?? false;
      checkbox.disabled = registration === null;

      if (saveError) {
        status.textContent = saveError;
      } else if (registration === null) {
        status.textContent =
          "Use the installed Windows app to change startup registration.";
      } else if (enabled !== undefined && registration.registered !== enabled) {
        status.textContent =
          "Windows returned a different registration state. Try the change again.";
      } else if (registration.needs_update) {
        status.textContent =
          "The startup entry points to another location. Turn it off, then back on from this installation.";
      } else {
        status.textContent = registration.registered
          ? "Startup entry registered for this Windows user."
          : "Startup is off.";
      }
    } catch (error: unknown) {
      const message =
        typeof error === "string"
          ? error
          : "Could not check startup registration.";
      status.textContent = `${saveError || message} Reopen Settings to verify the current state.`;
    } finally {
      busy = false;
      if (
        hadFocus &&
        dialog.open &&
        !checkbox.disabled &&
        document.activeElement === document.body
      ) {
        checkbox.focus();
      }
    }
  };

  checkbox.addEventListener("change", () => void synchronize(checkbox.checked));

  new MutationObserver(() => {
    if (dialog.open) {
      void synchronize();
    }
  }).observe(dialog, { attributes: true, attributeFilter: ["open"] });
}
