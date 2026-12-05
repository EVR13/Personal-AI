import { invoke } from "@tauri-apps/api/core";

export type MemorySuggestion = {
  name: string;
  fact: string;
};

export function setupMemorySuggestions(onSaved: (path: string) => void) {
  const card = document.querySelector<HTMLElement>("#memory-suggestion");
  const evidence = document.querySelector<HTMLParagraphElement>(
    "#memory-suggestion-evidence",
  );
  const form = document.querySelector<HTMLFormElement>(
    "#memory-suggestion-form",
  );
  const destination = document.querySelector<HTMLParagraphElement>(
    "#memory-suggestion-vault",
  );
  const fields = document.querySelector<HTMLFieldSetElement>(
    "#memory-suggestion-fields",
  );
  const name = document.querySelector<HTMLInputElement>(
    "#memory-suggestion-name",
  );
  const fact = document.querySelector<HTMLTextAreaElement>(
    "#memory-suggestion-fact",
  );
  const review = document.querySelector<HTMLButtonElement>(
    "#memory-suggestion-review",
  );
  const dismiss = document.querySelector<HTMLButtonElement>(
    "#memory-suggestion-dismiss",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#memory-suggestion-status",
  );
  const composer = document.querySelector<HTMLTextAreaElement>("#chat-message");

  if (
    !card ||
    !evidence ||
    !form ||
    !destination ||
    !fields ||
    !name ||
    !fact ||
    !review ||
    !dismiss ||
    !status ||
    !composer
  ) {
    throw new Error(
      "The memory suggestion card is missing a required element.",
    );
  }

  let selectedVault: string | null = null;
  let pending: { suggestion: MemorySuggestion; vault: string } | null = null;
  let generation = 0;
  const handled = new Set<string>();

  const clear = (): void => {
    const hadFocus = card.contains(document.activeElement);
    generation += 1;
    pending = null;
    card.hidden = true;
    form.hidden = true;
    form.reset();
    fields.disabled = false;
    evidence.hidden = false;
    evidence.textContent = "";
    review.hidden = false;
    dismiss.disabled = false;
    dismiss.textContent = "Dismiss";
    status.textContent = "";

    if (hadFocus) {
      composer.focus();
    }
  };

  review.addEventListener("click", () => {
    if (!pending) {
      return;
    }

    destination.textContent = `Save to ${pending.vault}`;
    name.value = pending.suggestion.name;
    fact.value = pending.suggestion.fact;
    form.hidden = false;
    review.hidden = true;
    fact.focus();
  });

  dismiss.addEventListener("click", () => {
    if (pending) {
      handled.add(pending.suggestion.name);
    }
    clear();
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const reviewed = pending;
    if (!reviewed || form.hidden || fields.disabled) {
      return;
    }

    const request = generation;
    fields.disabled = true;
    dismiss.disabled = true;
    status.textContent = "Saving memory…";

    try {
      const path = await invoke<string>("remember_fact", {
        name: name.value,
        fact: fact.value,
        expectedVault: reviewed.vault,
      });
      if (selectedVault === reviewed.vault) {
        handled.add(reviewed.suggestion.name);
      }
      onSaved(path);

      if (request === generation) {
        pending = null;
        form.reset();
        form.hidden = true;
        evidence.hidden = true;
        dismiss.textContent = "Close";
        status.textContent = `Saved ${path}`;
      }
    } catch (error: unknown) {
      if (request === generation) {
        status.textContent =
          typeof error === "string"
            ? error
            : "Could not save the suggested memory.";
      }
    } finally {
      if (request === generation) {
        fields.disabled = false;
        dismiss.disabled = false;
        if (
          document.activeElement === document.body &&
          card.getClientRects().length > 0
        ) {
          if (pending) {
            name.focus();
          } else {
            dismiss.focus();
          }
        }
      }
    }
  });

  return {
    clear,
    offer(suggestion: MemorySuggestion | null): void {
      if (!suggestion || !selectedVault || handled.has(suggestion.name)) {
        return;
      }

      pending = { suggestion, vault: selectedVault };
      evidence.textContent = suggestion.fact;
      card.hidden = false;
      status.textContent = "Review the fact before saving it to Obsidian.";
    },
    setVault(path: string | null): void {
      if (path !== selectedVault) {
        selectedVault = path;
        handled.clear();
        clear();
      }
    },
  };
}
