import { invoke } from "@tauri-apps/api/core";

type LearningEntry = {
  created_ms: number;
  model: string;
  outcome: string;
  memory_kind: string | null;
  path: string | null;
};

type LearningView = {
  vault: string | null;
  enabled: boolean;
  entries: LearningEntry[];
};

const OUTCOMES: Record<string, string> = {
  saved: "Saved",
  skipped: "Skipped",
  duplicate: "Already handled",
  unavailable: "Model check unavailable",
  failed: "Save failed",
  cancelled: "Cancelled",
  unconfirmed: "Write unconfirmed",
};

const ATTENTION = new Set([
  "unavailable",
  "failed",
  "cancelled",
  "unconfirmed",
]);

function renderEntry(entry: LearningEntry): HTMLLIElement {
  const item = document.createElement("li");
  const details = document.createElement("details");
  const summary = document.createElement("summary");

  const time = document.createElement("time");
  const date = new Date(entry.created_ms);
  time.dateTime = date.toISOString();
  time.textContent = date.toLocaleString();

  const badge = document.createElement("span");
  badge.className = "graph-badge";
  badge.dataset.outcome = entry.outcome;
  badge.textContent = OUTCOMES[entry.outcome] ?? entry.outcome;

  const fields = document.createElement("dl");
  const values = [
    ["Model", entry.model],
    ["Source", "Completed Chat"],
    ["Memory type", entry.memory_kind],
    ["Saved note", entry.path],
  ] as const;

  for (const [label, value] of values) {
    if (!value) continue;
    const term = document.createElement("dt");
    const definition = document.createElement("dd");
    term.textContent = label;
    definition.textContent = value;
    fields.append(term, definition);
  }

  summary.append(time, badge);
  details.append(summary, fields);
  item.append(details);
  return item;
}

export function setupChatLearning(openHistory: () => void): () => void {
  const toggle = document.querySelector<HTMLInputElement>(
    "#chat-learning-enabled",
  );
  const status = document.querySelector<HTMLElement>("#chat-learning-status");
  const historyStatus = document.querySelector<HTMLElement>(
    "#chat-learning-history-status",
  );
  const entries = document.querySelector<HTMLOListElement>(
    "#chat-learning-entries",
  );
  const vaultLabel = document.querySelector<HTMLElement>("#history-vault");
  const filter = document.querySelector<HTMLSelectElement>("#history-filter");
  const refreshButton =
    document.querySelector<HTMLButtonElement>("#history-refresh");
  const openButton = document.querySelector<HTMLButtonElement>(
    "#open-learning-history",
  );
  const settings = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const closeSettings =
    document.querySelector<HTMLButtonElement>("#connection-close");

  if (
    !toggle ||
    !status ||
    !historyStatus ||
    !entries ||
    !vaultLabel ||
    !filter ||
    !refreshButton ||
    !openButton ||
    !settings ||
    !closeSettings
  ) {
    throw new Error("Chat learning controls are incomplete.");
  }

  let view: LearningView | null = null;
  let revision = 0;
  let saving = false;

  const render = (): void => {
    if (!view) return;
    if (!view.vault) {
      historyStatus.textContent =
        "Choose a vault in Settings to see its learning history.";
      return;
    }

    const rows = view.entries.filter((entry) => {
      if (filter.value === "all") return true;
      if (filter.value === "attention") return ATTENTION.has(entry.outcome);
      return entry.outcome === filter.value;
    });

    entries.replaceChildren(...rows.map(renderEntry));

    if (view.entries.length === 0) {
      historyStatus.textContent = "No learning decisions for this vault yet.";
    } else if (rows.length === 0) {
      historyStatus.textContent = "No decisions match this filter.";
    } else {
      historyStatus.textContent = `Showing ${rows.length} of ${view.entries.length} recent decisions.`;
    }
  };

  const refresh = async (): Promise<void> => {
    const request = ++revision;
    view = null;
    toggle.disabled = true;
    refreshButton.setAttribute("aria-disabled", "true");
    entries.replaceChildren();
    vaultLabel.textContent = "";
    historyStatus.textContent = "Reading Learning history…";

    try {
      const result = await invoke<LearningView>("load_chat_learning");
      if (request !== revision) return;

      view = result;
      toggle.checked = result.enabled;
      toggle.disabled = saving || result.vault === null;
      status.textContent = result.vault
        ? result.enabled
          ? "Automatic learning is on for this vault."
          : "Automatic learning is off for this vault."
        : "Choose an available vault to enable automatic learning.";

      if (result.vault) {
        const name = result.vault
          .replace(/[\\/]+$/, "")
          .split(/[\\/]/)
          .pop();
        vaultLabel.textContent = name || "Selected vault";
      }
      render();
    } catch {
      if (request !== revision) return;
      toggle.checked = false;
      status.textContent =
        "Could not read the learning setting. Use History to retry.";
      historyStatus.textContent =
        "Could not read Learning history. Try Refresh.";
    } finally {
      if (request === revision) refreshButton.removeAttribute("aria-disabled");
    }
  };

  toggle.addEventListener("change", async () => {
    const expectedVault = view?.vault;
    if (saving || !expectedVault) return;

    const enabled = toggle.checked;
    saving = true;
    toggle.disabled = true;
    status.textContent = "Saving the learning setting…";

    let failed = false;
    try {
      await invoke("set_chat_learning", { expectedVault, enabled });
    } catch {
      failed = true;
    } finally {
      saving = false;
      await refresh();
      if (failed && view?.vault === expectedVault) {
        status.textContent = "Could not save the learning setting. Try again.";
      }
    }
  });

  filter.addEventListener("change", render);
  refreshButton.addEventListener("click", () => {
    if (refreshButton.getAttribute("aria-disabled") !== "true") void refresh();
  });

  openButton.addEventListener("click", () => {
    if (closeSettings.disabled) return;
    settings.close();
    openHistory();
  });

  return () => void refresh();
}
