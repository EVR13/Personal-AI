import { invoke } from "@tauri-apps/api/core";

type SavedMemory = {
  name: string;
  path: string;
  fact: string;
  truncated: boolean;
};

type MemoryCatalog = {
  notes: SavedMemory[];
  unreadable: number;
};

function element<T extends HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) {
    throw new Error(`The EVR workspace is missing ${selector}.`);
  }
  return found;
}

export function setupWorkspace() {
  const chatView = element<HTMLElement>("#chat-view");
  const memoryView = element<HTMLElement>("#memory-view");
  const chatButton = element<HTMLButtonElement>("#show-chat");
  const memoryButton = element<HTMLButtonElement>("#show-memory");
  const memoryHeading = element<HTMLHeadingElement>("#memory-heading");
  const refreshButton = element<HTMLButtonElement>("#memory-refresh");
  const list = element<HTMLUListElement>("#memory-list");
  const status = element<HTMLParagraphElement>("#memory-list-status");
  const detail = element<HTMLElement>("#memory-detail");
  const detailName = element<HTMLHeadingElement>("#memory-note-name");
  const detailPath = element<HTMLParagraphElement>("#memory-note-path");
  const detailFact = element<HTMLParagraphElement>("#memory-note-fact");
  const useButton = element<HTMLButtonElement>("#memory-use");
  const input = element<HTMLTextAreaElement>("#chat-message");
  const noteInput = element<HTMLInputElement>("#chat-note");
  const chatStatus = element<HTMLParagraphElement>("#chat-status");

  let notes: SavedMemory[] = [];
  let selection: SavedMemory | undefined;
  let revision = 0;

  function showSelection(): void {
    detail.hidden = selection === undefined;
    detailName.textContent = selection?.name ?? "";
    detailPath.textContent = selection
      ? `${selection.path}${selection.truncated ? " · excerpt shortened" : ""}`
      : "";
    detailFact.textContent = selection?.fact ?? "";
    for (const button of list.querySelectorAll<HTMLButtonElement>("button")) {
      button.setAttribute(
        "aria-pressed",
        String(button.dataset.path === selection?.path),
      );
    }
  }

  function renderList(): void {
    list.replaceChildren();
    for (const note of notes) {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = note.name;
      button.dataset.path = note.path;
      button.addEventListener("click", () => {
        selection = note;
        showSelection();
      });
      item.append(button);
      list.append(item);
    }
    showSelection();
  }

  async function refresh(preferredPath = selection?.path): Promise<void> {
    const request = ++revision;
    refreshButton.disabled = true;
    status.textContent = "Reading saved memories…";

    try {
      const catalog = await invoke<MemoryCatalog | null>("list_memories");
      if (request !== revision) {
        return;
      }

      notes = catalog?.notes ?? [];
      selection = notes.find((note) => note.path === preferredPath) ?? notes[0];
      if (catalog === null) {
        status.textContent = "Choose an Obsidian vault in Settings.";
      } else if (notes.length === 0) {
        status.textContent = "No saved facts yet.";
      } else {
        status.textContent = `${notes.length} saved ${notes.length === 1 ? "fact" : "facts"}.`;
      }
      if (catalog && catalog.unreadable > 0) {
        status.textContent += " Some matching files could not be read.";
      }
      renderList();
    } catch (error: unknown) {
      if (request === revision) {
        notes = [];
        selection = undefined;
        renderList();
        status.textContent =
          typeof error === "string"
            ? error
            : "Could not load saved memories. Try Refresh.";
      }
    } finally {
      if (request === revision) {
        refreshButton.disabled = false;
      }
    }
  }

  function showView(memory: boolean): void {
    chatView.hidden = memory;
    memoryView.hidden = !memory;
    chatButton.setAttribute("aria-pressed", String(!memory));
    memoryButton.setAttribute("aria-pressed", String(memory));
    if (memory) {
      memoryHeading.focus();
      void refresh();
    } else {
      input.focus();
    }
  }

  chatButton.addEventListener("click", () => showView(false));
  memoryButton.addEventListener("click", () => showView(true));
  refreshButton.addEventListener("click", () => void refresh());
  useButton.addEventListener("click", () => {
    if (selection) {
      noteInput.value = selection.path;
      noteInput.dispatchEvent(new Event("input"));
      showView(false);
    }
  });

  return {
    setChatBusy(busy: boolean): void {
      memoryButton.disabled = busy;
    },
    vaultChanged(): void {
      ++revision;
      notes = [];
      selection = undefined;
      status.textContent = "";
      refreshButton.disabled = false;
      renderList();
      if (noteInput.value.trim()) {
        noteInput.value = "";
        noteInput.dispatchEvent(new Event("input"));
        chatStatus.textContent =
          "Obsidian attachment cleared after the vault changed.";
      }
      if (!memoryView.hidden) {
        void refresh();
      }
    },
    memorySaved(path: string): void {
      if (!memoryView.hidden) {
        void refresh(path);
      }
    },
  };
}
