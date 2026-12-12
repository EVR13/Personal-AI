import { invoke } from "@tauri-apps/api/core";
import { focusSettingsControl } from "./settings-navigation";

type GraphifyReport = { vault: string } & (
  | { state: "missing" | "unavailable" | "invalid" | "too_large" }
  | {
      state: "readable";
      nodes: number;
      links: number;
      modified_ms: number | null;
      newer_notes: number | null;
      missing_notes: number | null;
      rebuild_recommended: boolean;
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
    );
  }

  if (report.missing_notes) {
    parts.push(
      report.missing_notes === 1
        ? "This export references one memory that is no longer active."
        : `This export references ${report.missing_notes} memories that are no longer active.`,
    );
  }

  return parts.join(" ");
}

function setupGraphifyNotifications(
  dialog: HTMLDialogElement,
): () => Promise<void> {
  const checkbox = document.querySelector<HTMLInputElement>(
    "#graphify-notifications-enabled",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#graphify-notifications-status",
  );
  if (!checkbox || !status) {
    throw new Error("Graphify notification settings are missing.");
  }

  let busy = false;

  const showStatus = (message: string): void => {
    status.hidden = message === "";
    status.textContent = message;
  };

  const load = async (): Promise<void> => {
    if (busy) return;
    busy = true;
    checkbox.disabled = true;
    showStatus("");

    try {
      const enabled = await invoke<boolean | null>(
        "load_graphify_notifications",
      );
      checkbox.checked = enabled === true;
      checkbox.disabled = enabled === null;
      if (enabled === null) {
        showStatus("Windows reminders are available in the installed EVR app.");
      }
    } catch {
      showStatus(
        "Could not read the reminder setting. Reopen Settings to retry.",
      );
    } finally {
      busy = false;
    }
  };

  checkbox.addEventListener("change", async () => {
    if (busy) return;
    const enabled = checkbox.checked;
    const hadFocus = document.activeElement === checkbox;
    busy = true;
    checkbox.disabled = true;
    showStatus("Saving reminder setting…");

    try {
      await invoke("set_graphify_notifications", { enabled });
      showStatus(
        enabled
          ? "Windows reminders enabled."
          : "Windows reminders turned off.",
      );
    } catch {
      checkbox.checked = !enabled;
      showStatus("Could not save the reminder setting. Try again.");
    } finally {
      busy = false;
      checkbox.disabled = false;
      if (hadFocus && dialog.open && document.activeElement === document.body) {
        checkbox.focus();
      }
    }
  });

  return load;
}

export function setupVaultSettings(
  onVaultChanged: () => void,
  onMemorySaved: (path: string) => void,
  onVaultSelection: (path: string | null) => void,
): () => Promise<void> {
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

  const suggestion = document.querySelector<HTMLElement>(
    "#graphify-suggestion",
  );
  const suggestionText = document.querySelector<HTMLParagraphElement>(
    "#graphify-suggestion-text",
  );
  const reviewRebuild = document.querySelector<HTMLButtonElement>(
    "#graphify-suggestion-review",
  );
  const dismissRebuild = document.querySelector<HTMLButtonElement>(
    "#graphify-suggestion-dismiss",
  );
  const rebuildDetails = document.querySelector<HTMLDetailsElement>(
    "#vault-graphify-rebuild",
  );
  const rebuildSummary = document.querySelector<HTMLElement>(
    "#vault-graphify-rebuild > summary",
  );
  const settingsButton =
    document.querySelector<HTMLButtonElement>("#connection-open");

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
    !suggestion ||
    !suggestionText ||
    !reviewRebuild ||
    !dismissRebuild ||
    !rebuildDetails ||
    !rebuildSummary ||
    !settingsButton ||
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

  type RebuildSuggestion = {
    vault: string;
    modified: number;
    count: number;
  };

  let activeSuggestion: RebuildSuggestion | null = null;
  const dismissedExports = new Map<string, number>();

  const showSuggestion = (next: RebuildSuggestion | null): void => {
    const hadFocus = suggestion.contains(document.activeElement);
    activeSuggestion = next;
    suggestion.hidden = next === null;
    const message = next
      ? `${next.count} saved memories changed since the last Graphify export. Rebuild to refresh their links.`
      : "";
    if (suggestionText.textContent !== message) {
      suggestionText.textContent = message;
    }
    if (!next && hadFocus) settingsButton.focus();
  };

  const updateSuggestion = (report: GraphifyReport | null): void => {
    if (
      report?.state !== "readable" ||
      !report.rebuild_recommended ||
      report.modified_ms === null ||
      dismissedExports.get(report.vault) === report.modified_ms ||
      rebuild?.vault === report.vault
    ) {
      showSuggestion(null);
      return;
    }

    showSuggestion({
      vault: report.vault,
      modified: report.modified_ms,
      count: (report.newer_notes ?? 0) + (report.missing_notes ?? 0),
    });
  };

  reviewRebuild.addEventListener("click", () => {
    if (!activeSuggestion || dialog.open) return;
    rebuildDetails.open = true;
    focusSettingsControl(rebuildSummary);
  });

  dismissRebuild.addEventListener("click", () => {
    if (!activeSuggestion) return;
    dismissedExports.set(activeSuggestion.vault, activeSuggestion.modified);
    showSuggestion(null);
  });

  let graphifyRevision = 0;

  const refreshGraphify = async (): Promise<void> => {
    const request = ++graphifyRevision;
    const vault = selectedPath;

    if (!vault) {
      graphifyRefresh.disabled = true;
      graphifyStatus.textContent =
        "Choose a vault to check its Graphify export.";
      showSuggestion(null);
      return;
    }

    const restoreFocus = document.activeElement === graphifyRefresh;
    graphifyRefresh.disabled = true;
    if (dialog.open) {
      graphifyStatus.textContent = "Checking Graphify export…";
    }

    try {
      const report = await invoke<GraphifyReport | null>(
        "load_graphify_status",
      );
      if (request !== graphifyRevision) return;

      const currentReport = report?.vault === vault ? report : null;
      updateSuggestion(currentReport);
      graphifyStatus.textContent = currentReport
        ? describeGraphifyExport(currentReport)
        : "The selected vault changed. Refresh Graphify status.";
    } catch {
      if (request === graphifyRevision) {
        showSuggestion(null);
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

  const loadGraphifyNotifications = setupGraphifyNotifications(dialog);

  new MutationObserver(() => {
    if (dialog.open) {
      void refreshGraphify();
      void loadGraphifyNotifications();
    }
  }).observe(dialog, {
    attributes: true,
    attributeFilter: ["open"],
  });

  window.addEventListener("focus", () => {
    if (!document.hidden) void refreshGraphify();
  });

  const showSelection = (selection: string | null): void => {
    if (selection !== selectedPath) {
      graphifyRebuildStatus.textContent = "";
      showSuggestion(null);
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
        showSuggestion(null);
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
        await refreshGraphify();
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

  return refreshGraphify;
}
