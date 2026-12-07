import { invoke } from "@tauri-apps/api/core";

type ConnectionSettings = {
  port: number;
  model: string;
};

export function setupConnectionSettings(
  sendButton: HTMLButtonElement,
): (busy: boolean) => void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const openButton =
    document.querySelector<HTMLButtonElement>("#connection-open");
  const closeButton =
    document.querySelector<HTMLButtonElement>("#connection-close");
  const summary =
    document.querySelector<HTMLParagraphElement>("#active-connection");
  const form = document.querySelector<HTMLFormElement>("#connection-form");
  const fields =
    document.querySelector<HTMLFieldSetElement>("#connection-fields");
  const port = document.querySelector<HTMLInputElement>("#connection-port");
  const model = document.querySelector<HTMLInputElement>("#connection-model");
  const status =
    document.querySelector<HTMLParagraphElement>("#connection-status");

  if (
    !dialog ||
    !openButton ||
    !closeButton ||
    !summary ||
    !form ||
    !fields ||
    !port ||
    !model ||
    !status
  ) {
    throw new Error(
      "The LM Studio settings dialog is missing a required element.",
    );
  }

  openButton.addEventListener("click", () => dialog.showModal());
  dialog.addEventListener("close", () => {
    if (document.activeElement === document.body) {
      openButton.focus();
    }
  });

  let hasLoadedSettings = false;

  const runSettingsAction = async (
    pending: string,
    success: string,
    action: () => Promise<ConnectionSettings>,
  ): Promise<void> => {
    fields.disabled = true;
    sendButton.disabled = true;
    status.textContent = pending;

    try {
      const settings = await action();
      port.value = String(settings.port);
      model.value = settings.model;
      const connectionLabel = `${settings.model} · Port ${settings.port}`;
      summary.textContent = connectionLabel;
      summary.title = connectionLabel;
      hasLoadedSettings = true;
      status.textContent = success;
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not access LM Studio settings.";
      if (!hasLoadedSettings) {
        summary.textContent = "LM Studio settings unavailable";
      }
    } finally {
      fields.disabled = false;
      sendButton.disabled = false;
      if (dialog.open && document.activeElement === document.body) {
        closeButton.focus();
      }
    }
  };

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    if (sendButton.disabled) {
      return;
    }

    void runSettingsAction(
      "Saving LM Studio settings…",
      "Settings saved.",
      () =>
        invoke<ConnectionSettings>("save_connection_settings", {
          settings: { port: port.valueAsNumber, model: model.value },
        }),
    );
  });

  void runSettingsAction("Loading LM Studio settings…", "", () =>
    invoke<ConnectionSettings>("load_connection_settings"),
  );

  return (busy) => {
    fields.disabled = busy;
    openButton.disabled = busy;
  };
}
