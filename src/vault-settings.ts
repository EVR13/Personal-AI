import { invoke } from "@tauri-apps/api/core";

type GraphifyReport = { vault: string } & (
  | { state: "missing" | "unavailable" | "invalid" | "too_large" }
  | {
      state: "readable";
      nodes: number;
      links: number;
      modified_ms: number | null;
      newer_notes: number | null;
    }
);

type GraphifyRebuild = {
  folder: string;
  notes: number;
  port: number;
  model: string;
};

function describeGraphifyExport(report: GraphifyReport): string {
  if (report.state !== "readable") {
    return {
      missing: "Export not found. Build the Graphify export for this vault.",
      unavailable:
        "Could not open the export. Check the vault folder and file access.",
      invalid: "The export format is invalid. Rebuild it and refresh.",
      too_large: "The export exceeds EVR’s 1 MiB limit.",
    }[report.state];
  }

  const parts = [
    `Export readable. ${report.nodes} nodes, ${report.links} links.`,
  ];
  if (report.modified_ms !== null) {
    const modified = new Date(report.modified_ms).toLocaleString();
    parts.push(`Last modified ${modified}.`);
  }

  if (report.newer_notes === null) {
    parts.push("Could not check all saved memory timestamps.");
  } else if (report.newer_notes === 0) {
    parts.push("No saved memories are newer than this export.");
  } else {
    parts.push(
      report.newer_notes === 1
        ? "One saved memory is newer than this export."
        : `${report.newer_notes} saved memories are newer than this export.`,
      "Rebuild the export to include recent changes.",
    );
  }

  return parts.join(" ");
}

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
  const graphifyRefresh = document.querySelector<HTMLButtonElement>(
    "#vault-graphify-refresh",
  );
  const graphifyStatus = document.querySelector<HTMLParagraphElement>(
    "#vault-graphify-status",
  );
  const graphifyPrepare = document.querySelector<HTMLButtonElement>(
    "#vault-graphify-prepare",
  );
  const graphifyApply = document.querySelector<HTMLButtonElement>(
    "#vault-graphify-apply",
  );
  const graphifyDiscard = document.querySelector<HTMLButtonElement>(
    "#vault-graphify-discard",
  );
  const graphifyRebuildStatus = document.querySelector<HTMLParagraphElement>(
    "#vault-graphify-rebuild-status",
  );
  const graphifyInstructions = document.querySelector<HTMLPreElement>(
    "#vault-graphify-instructions",
  );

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
    !graphifyRefresh ||
    !graphifyStatus ||
    !graphifyPrepare ||
    !graphifyApply ||
    !graphifyDiscard ||
    !graphifyRebuildStatus ||
    !graphifyInstructions ||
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

  let rebuild: { vault: string; instructions: GraphifyRebuild } | null = null;

  const showRebuild = (busy: boolean): void => {
    const instructions =
      rebuild?.vault === selectedPath ? rebuild.instructions : null;
    graphifyPrepare.disabled = busy || selectedPath === null;
    graphifyApply.disabled = busy || instructions === null;
    graphifyDiscard.disabled = busy || rebuild === null;
    graphifyInstructions.hidden = instructions === null;
    graphifyInstructions.textContent = instructions
      ? [
          `Prepared folder: ${instructions.folder}`,
          `LM Studio port: ${instructions.port}`,
          `Model ID: ${instructions.model}`,
        ].join("\n")
      : "";
  };

  let graphifyRevision = 0;

  const refreshGraphify = async (): Promise<void> => {
    const request = ++graphifyRevision;
    const vault = selectedPath;

    graphifyRefresh.disabled = vault === null;
    if (!vault) {
      graphifyStatus.textContent =
        "Choose a vault to check its Graphify export.";
      return;
    }
    if (!dialog.open) {
      graphifyStatus.textContent = "";
      return;
    }

    const restoreFocus = document.activeElement === graphifyRefresh;
    graphifyRefresh.disabled = true;
    graphifyStatus.textContent = "Checking Graphify export…";

    try {
      const report = await invoke<GraphifyReport | null>(
        "load_graphify_status",
      );
      if (request !== graphifyRevision) return;

      graphifyStatus.textContent =
        report?.vault === vault
          ? describeGraphifyExport(report)
          : "The selected vault changed. Refresh Graphify status.";
    } catch {
      if (request === graphifyRevision) {
        graphifyStatus.textContent =
          "Could not check Graphify status. Try Refresh.";
      }
    } finally {
      if (request === graphifyRevision) {
        graphifyRefresh.disabled = selectedPath === null;
        if (
          restoreFocus &&
          dialog.open &&
          document.activeElement === document.body
        ) {
          graphifyRefresh.focus();
        }
      }
    }
  };

  graphifyRefresh.addEventListener("click", () => void refreshGraphify());

  new MutationObserver(() => void refreshGraphify()).observe(dialog, {
    attributes: true,
    attributeFilter: ["open"],
  });

  const showSelection = (selection: string | null): void => {
    if (selection !== selectedPath) {
      graphifyRebuildStatus.textContent = "";
    }
    selectedPath = selection;
    onVaultSelection(selection);
    path.textContent = selection ?? "No vault selected.";
    choose.textContent = selection
      ? "Change vault folder"
      : "Choose vault folder";
    memoryStatus.textContent = selection
      ? ""
      : "Choose a vault to remember a fact.";
    void refreshGraphify();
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
    showRebuild(true);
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
      showRebuild(false);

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

  graphifyPrepare.addEventListener("click", () => {
    const vault = selectedPath;
    if (vault === null) return;

    void runVaultAction(
      "Preparing a temporary rebuild folder…",
      async () => {
        const instructions = await invoke<GraphifyRebuild>(
          "prepare_graphify_rebuild",
        );
        rebuild = { vault, instructions };
        const count = instructions.notes;
        graphifyRebuildStatus.textContent = `Prepared ${count} ${count === 1 ? "memory" : "memories"}. Run Graphify in the folder shown below.`;
      },
      graphifyRebuildStatus,
    );
  });

  graphifyApply.addEventListener("click", () => {
    void runVaultAction(
      "Checking the rebuilt export…",
      async () => {
        await invoke("apply_graphify_rebuild");
        rebuild = null;
        graphifyRebuildStatus.textContent = "Rebuilt export applied.";
        await refreshGraphify();
      },
      graphifyRebuildStatus,
    );
  });

  graphifyDiscard.addEventListener("click", () => {
    void runVaultAction(
      "Discarding the temporary rebuild…",
      async () => {
        await invoke("discard_graphify_rebuild");
        rebuild = null;
        graphifyRebuildStatus.textContent = "Temporary rebuild discarded.";
      },
      graphifyRebuildStatus,
    );
  });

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
