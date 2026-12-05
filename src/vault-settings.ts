import { invoke } from "@tauri-apps/api/core";

export function setupVaultSettings(
  onVaultChanged: () => void,
  onMemorySaved: (path: string) => void,
  onVaultSelection: (path: string | null) => void,
): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const closeButton =
    document.querySelector<HTMLButtonElement>("#connection-close");
  const choose = document.querySelector<HTMLButtonElement>("#vault-choose");
  const disconnect =
    document.querySelector<HTMLButtonElement>("#vault-disconnect");
  const path = document.querySelector<HTMLParagraphElement>("#vault-path");
  const status = document.querySelector<HTMLParagraphElement>("#vault-status");
  const memoryForm = document.querySelector<HTMLFormElement>("#memory-form");
  const memoryFields =
    document.querySelector<HTMLFieldSetElement>("#memory-fields");
  const memoryName = document.querySelector<HTMLInputElement>("#memory-name");
  const memoryFact =
    document.querySelector<HTMLTextAreaElement>("#memory-fact");
  const memoryStatus =
    document.querySelector<HTMLParagraphElement>("#memory-status");

  if (
    !dialog ||
    !closeButton ||
    !choose ||
    !disconnect ||
    !path ||
    !status ||
    !memoryForm ||
    !memoryFields ||
    !memoryName ||
    !memoryFact ||
    !memoryStatus
  ) {
    throw new Error(
      "The Obsidian vault settings are missing a required element.",
    );
  }

  dialog.addEventListener("cancel", (event) => {
    if (closeButton.disabled) {
      event.preventDefault();
    }
  });

  let selectedPath: string | null = null;

  const showSelection = (selection: string | null): void => {
    selectedPath = selection;
    onVaultSelection(selection);
    path.textContent = selection ?? "No vault selected.";
    choose.textContent = selection
      ? "Change vault folder"
      : "Choose vault folder";
    memoryStatus.textContent = selection
      ? ""
      : "Choose a vault to remember a fact.";
  };

  const runVaultAction = async (
    pending: string,
    action: () => Promise<void>,
    feedback = status,
  ): Promise<void> => {
    const lockDialog = dialog.open;
    if (lockDialog) {
      closeButton.disabled = true;
    }

    choose.disabled = true;
    disconnect.disabled = true;
    memoryFields.disabled = true;
    feedback.textContent = pending;

    try {
      await action();
    } catch (error: unknown) {
      feedback.textContent =
        typeof error === "string"
          ? error
          : "Could not complete the vault action.";
    } finally {
      if (lockDialog) {
        closeButton.disabled = false;
      }

      choose.disabled = false;
      disconnect.disabled = selectedPath === null;
      memoryFields.disabled = selectedPath === null;

      if (document.activeElement === document.body) {
        if (dialog.open) {
          choose.focus();
        } else if (
          feedback === memoryStatus &&
          !memoryForm.closest("[hidden]")
        ) {
          memoryName.focus();
        }
      }
    }
  };

  choose.addEventListener("click", () => {
    void runVaultAction("Choose your Obsidian vault folder…", async () => {
      const selection = await invoke<string | null>("choose_obsidian_vault");
      if (selection === null) {
        status.textContent = "Folder selection canceled.";
        return;
      }

      const changed = selection !== selectedPath;
      showSelection(selection);
      if (changed) {
        onVaultChanged();
      }
      status.textContent = "Vault folder saved.";
    });
  });

  disconnect.addEventListener("click", () => {
    void runVaultAction("Disconnecting vault…", async () => {
      await invoke("disconnect_obsidian_vault");
      showSelection(null);
      onVaultChanged();
      status.textContent = "Vault disconnected.";
    });
  });

  memoryForm.addEventListener("submit", (event) => {
    event.preventDefault();
    if (memoryFields.disabled) {
      return;
    }

    void runVaultAction(
      "Saving the memory note…",
      async () => {
        const note = await invoke<string>("remember_fact", {
          name: memoryName.value,
          fact: memoryFact.value,
          expectedVault: null,
        });
        memoryForm.reset();
        memoryStatus.textContent = `Saved ${note}`;
        onMemorySaved(note);
      },
      memoryStatus,
    );
  });

  void runVaultAction("Loading vault selection…", async () => {
    showSelection(await invoke<string | null>("load_obsidian_vault"));
    status.textContent = "";
  });
}
