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
  const detect =
    document.querySelector<HTMLButtonElement>("#connection-detect");
  const detected = document.querySelector<HTMLElement>("#connection-detected");
  const picker = document.querySelector<HTMLSelectElement>(
    "#connection-model-picker",
  );
  const detectStatus = document.querySelector<HTMLParagraphElement>(
    "#connection-detect-status",
  );

  if (
    !dialog ||
    !openButton ||
    !closeButton ||
    !summary ||
    !form ||
    !fields ||
    !port ||
    !model ||
    !status ||
    !detect ||
    !detected ||
    !picker ||
    !detectStatus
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

  let detectionRevision = 0;

  const syncPicker = (): void => {
    picker.value = model.value.trim();
    if (picker.selectedIndex < 0) {
      picker.value = "";
    }
  };

  const showModelCount = (): void => {
    const count = picker.options.length - 1;
    detectStatus.textContent =
      count === 1
        ? "1 loaded chat model found."
        : `${count} loaded chat models found.`;
  };

  const clearDetection = (): void => {
    detectionRevision += 1;
    detect.removeAttribute("aria-disabled");
    detected.hidden = true;
    picker.disabled = true;
    picker.replaceChildren(new Option("Choose a loaded model", ""));
    detectStatus.textContent = "";
  };

  port.addEventListener("input", clearDetection);
  dialog.addEventListener("close", clearDetection);

  model.addEventListener("input", () => {
    if (!detected.hidden) {
      syncPicker();
      showModelCount();
    }
  });

  picker.addEventListener("change", () => {
    if (!picker.value) {
      syncPicker();
      return;
    }

    model.value = picker.value;
    detectStatus.textContent = "Model selected. Click Save settings to switch.";
  });

  detect.addEventListener("click", async () => {
    if (fields.disabled || detect.getAttribute("aria-disabled") === "true") {
      return;
    }
    if (!port.reportValidity()) {
      return;
    }

    clearDetection();
    const revision = detectionRevision;
    const requestedPort = port.valueAsNumber;
    const isCurrent = (): boolean =>
      revision === detectionRevision &&
      dialog.open &&
      port.valueAsNumber === requestedPort;

    detect.setAttribute("aria-disabled", "true");
    detectStatus.textContent = `Checking port ${requestedPort} for loaded chat models…`;

    try {
      const ids = await invoke<string[]>("detect_loaded_models", {
        port: requestedPort,
      });
      if (!isCurrent()) {
        return;
      }

      if (ids.length === 0) {
        detectStatus.textContent =
          "No chat models are loaded. Load one in LM Studio and retry.";
        return;
      }

      picker.append(...ids.map((id) => new Option(id, id)));
      picker.disabled = false;
      detected.hidden = false;
      syncPicker();
      showModelCount();
    } catch (error: unknown) {
      if (isCurrent()) {
        detectStatus.textContent =
          typeof error === "string"
            ? error
            : "Could not detect loaded models. Try again.";
      }
    } finally {
      if (revision === detectionRevision) {
        detect.removeAttribute("aria-disabled");
      }
    }
  });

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
      const portChanged = port.valueAsNumber !== settings.port;
      port.value = String(settings.port);
      model.value = settings.model;

      if (portChanged) {
        clearDetection();
      } else if (!detected.hidden) {
        syncPicker();
        showModelCount();
      }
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
