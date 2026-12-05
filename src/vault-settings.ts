import { invoke } from "@tauri-apps/api/core";

export function setupVaultSettings(): void {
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

  if (!dialog || !closeButton || !choose || !disconnect || !path || !status) {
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
    path.textContent = selection ?? "No vault selected.";
    choose.textContent = selection
      ? "Change vault folder"
      : "Choose vault folder";
  };

  const runVaultAction = async (
    pending: string,
    action: () => Promise<void>,
  ): Promise<void> => {
    const changingVault = dialog.open;
    if (changingVault) {
      closeButton.disabled = true;
    }

    choose.disabled = true;
    disconnect.disabled = true;
    status.textContent = pending;

    try {
      await action();
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not update the Obsidian vault.";
    } finally {
      if (changingVault) {
        closeButton.disabled = false;
      }

      choose.disabled = false;
      disconnect.disabled = selectedPath === null;
      if (dialog.open && document.activeElement === document.body) {
        choose.focus();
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

      showSelection(selection);
      status.textContent = "Vault folder saved.";
    });
  });

  disconnect.addEventListener("click", () => {
    void runVaultAction("Disconnecting vault…", async () => {
      await invoke("disconnect_obsidian_vault");
      showSelection(null);
      status.textContent = "Vault disconnected.";
    });
  });

  void runVaultAction("Loading vault selection…", async () => {
    showSelection(await invoke<string | null>("load_obsidian_vault"));
    status.textContent = "";
  });
}
