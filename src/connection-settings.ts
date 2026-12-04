import { invoke } from "@tauri-apps/api/core";

type ConnectionSettings = {
  port: number;
  model: string;
};

export function setupConnectionSettings(
  sendButton: HTMLButtonElement,
): HTMLFieldSetElement {
  const form = document.querySelector<HTMLFormElement>("#connection-form");
  const fields =
    document.querySelector<HTMLFieldSetElement>("#connection-fields");
  const port = document.querySelector<HTMLInputElement>("#connection-port");
  const model = document.querySelector<HTMLInputElement>("#connection-model");
  const status =
    document.querySelector<HTMLParagraphElement>("#connection-status");

  if (!form || !fields || !port || !model || !status) {
    throw new Error(
      "The LM Studio settings form is missing a required element.",
    );
  }

  const runSettingsAction = async (
    pending: string,
    action: () => Promise<ConnectionSettings>,
  ): Promise<void> => {
    fields.disabled = true;
    sendButton.disabled = true;
    status.textContent = pending;

    try {
      const settings = await action();
      port.value = String(settings.port);
      model.value = settings.model;
      status.textContent = `Current connection · Port ${settings.port} · ${settings.model}`;
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not access LM Studio settings.";
    } finally {
      fields.disabled = false;
      sendButton.disabled = false;
    }
  };

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    if (sendButton.disabled) {
      return;
    }

    void runSettingsAction("Saving LM Studio settings…", () =>
      invoke<ConnectionSettings>("save_connection_settings", {
        settings: { port: port.valueAsNumber, model: model.value },
      }),
    );
  });

  void runSettingsAction("Loading LM Studio settings…", () =>
    invoke<ConnectionSettings>("load_connection_settings"),
  );

  return fields;
}
