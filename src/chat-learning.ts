import { invoke } from "@tauri-apps/api/core";

type LearningView = {
  vault: string | null;
  enabled: boolean;
  entries: {
    created_ms: number;
    model: string;
    outcome: string;
    memory_kind: string | null;
    path: string | null;
  }[];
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

export function setupChatLearning(): () => void {
  const toggle = document.querySelector<HTMLInputElement>(
    "#chat-learning-enabled",
  );
  const status = document.querySelector<HTMLElement>("#chat-learning-status");
  const history = document.querySelector<HTMLDetailsElement>(
    "#chat-learning-history",
  );
  const historyStatus = document.querySelector<HTMLElement>(
    "#chat-learning-history-status",
  );
  const entries = document.querySelector<HTMLOListElement>(
    "#chat-learning-entries",
  );

  if (!toggle || !status || !history || !historyStatus || !entries) {
    throw new Error("Chat learning controls are incomplete.");
  }

  let vault: string | null = null;
  let revision = 0;

  const refresh = async (): Promise<void> => {
    const request = ++revision;
    toggle.disabled = true;
    entries.replaceChildren();

    try {
      const view = await invoke<LearningView>("load_chat_learning");
      if (request !== revision) return;

      vault = view.vault;
      toggle.checked = view.enabled;
      toggle.disabled = vault === null;
      status.textContent = vault
        ? view.enabled
          ? "Automatic learning is on for this vault."
          : "Automatic learning is off for this vault."
        : "Choose an available vault to enable automatic learning.";

      const rows = view.entries.map((entry) => {
        const row = document.createElement("li");
        const time = new Date(entry.created_ms).toLocaleString();
        row.textContent = [
          time,
          OUTCOMES[entry.outcome] ?? entry.outcome,
          entry.model,
          entry.memory_kind,
          entry.path,
        ]
          .filter(Boolean)
          .join(" · ");
        row.style.overflowWrap = "anywhere";
        return row;
      });
      entries.replaceChildren(...rows);
      historyStatus.textContent = rows.length
        ? "Most recent decisions for this vault."
        : "No learning decisions for this vault yet.";
    } catch {
      if (request === revision) {
        vault = null;
        toggle.checked = false;
        status.textContent =
          "Could not read learning settings. Reopen Learning history to retry.";
        historyStatus.textContent = "";
      }
    }
  };

  toggle.addEventListener("change", async () => {
    if (!vault) return;
    const request = ++revision;
    const expectedVault = vault;
    const enabled = toggle.checked;
    toggle.disabled = true;
    status.textContent = "Saving the learning setting…";

    try {
      await invoke("set_chat_learning", { expectedVault, enabled });
      if (request === revision) await refresh();
    } catch {
      if (request === revision) {
        await refresh();
        status.textContent =
          "Could not change the learning setting. Check the selected vault and try again.";
      }
    }
  });

  history.addEventListener("toggle", () => {
    if (history.open) void refresh();
  });

  return () => void refresh();
}
