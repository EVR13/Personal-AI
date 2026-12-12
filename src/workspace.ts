import { invoke } from "@tauri-apps/api/core";

type SavedMemory = {
  name: string;
  path: string;
  fact: string;
  truncated: boolean;
  scope: number[];
  version: number[] | null;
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

export function setupWorkspace(
  checkGraphify: () => void,
  refreshGraph: (reset: boolean) => void,
  refreshHistory: () => void,
) {
  const historyView = element<HTMLElement>("#history-view");
  const historyButton = element<HTMLButtonElement>("#show-history");
  const historyHeading = element<HTMLHeadingElement>("#history-heading");
  const graphView = element<HTMLElement>("#graph-view");
  const graphButton = element<HTMLButtonElement>("#show-graph");
  const graphHeading = element<HTMLHeadingElement>("#graph-heading");
  const graphControls = element<HTMLElement>("#graph-controls");
  const graphSearch = element<HTMLInputElement>("#graph-search");
  const menu = element<HTMLDetailsElement>("#workspace-menu");
  const assess = element<HTMLInputElement>("#chat-assess");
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

  const actionStatus = element<HTMLParagraphElement>("#memory-action-status");
  const correctButton = element<HTMLButtonElement>("#memory-correct");
  const forgetButton = element<HTMLButtonElement>("#memory-forget");
  const changeDialog = element<HTMLDialogElement>("#memory-change-dialog");
  const changeForm = element<HTMLFormElement>("#memory-change-form");
  const changeTitle = element<HTMLHeadingElement>("#memory-change-title");
  const changeNote = element<HTMLParagraphElement>("#memory-change-note");
  const changeCurrent = element<HTMLParagraphElement>("#memory-change-current");
  const changeEditor = element<HTMLElement>("#memory-change-editor");
  const changeFact = element<HTMLTextAreaElement>("#memory-change-fact");
  const changeStatus = element<HTMLParagraphElement>("#memory-change-status");
  const changeReview = element<HTMLButtonElement>("#memory-change-review");
  const changeCancel = element<HTMLButtonElement>("#memory-change-cancel");
  const changeConfirm = element<HTMLButtonElement>("#memory-change-confirm");

  let notes: SavedMemory[] = [];
  let selection: SavedMemory | undefined;
  let revision = 0;

  let pendingChange:
    | { mode: "correct" | "forget"; note: SavedMemory }
    | undefined;
  let changeOpener: HTMLButtonElement | undefined;
  let changeBusy = false;
  let canConfirm = false;

  function showSelection(): void {
    detail.hidden = selection === undefined;
    detailName.textContent = selection?.name ?? "";
    detailPath.textContent = selection
      ? `${selection.path}${selection.truncated ? " · preview only. Open the full note in Obsidian to make changes." : ""}`
      : "";
    detailFact.textContent = selection?.fact ?? "";

    correctButton.disabled = !selection?.version;
    forgetButton.disabled = !selection?.version;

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

  function showView(
    view: "graph" | "chat" | "memory" | "history",
    focus = true,
    preferredPath?: string,
  ): void {
    const graph = view === "graph";
    const memory = view === "memory";
    graphView.hidden = !graph;
    graphControls.hidden = !graph;
    graphSearch.hidden = !graph;
    memoryView.hidden = !memory;
    historyView.hidden = view !== "history";
    historyButton.setAttribute("aria-pressed", String(view === "history"));
    chatView.hidden = view !== "chat";
    graphButton.setAttribute("aria-pressed", String(graph));
    memoryButton.setAttribute("aria-pressed", String(memory));
    chatButton.setAttribute("aria-pressed", String(view === "chat"));
    menu.open = false;

    if (graph) {
      if (focus) graphHeading.focus();
      refreshGraph(false);
    } else if (memory) {
      if (focus) memoryHeading.focus();
      void refresh(preferredPath);
    } else if (view === "history") {
      if (focus) historyHeading.focus();
      refreshHistory();
    } else if (focus) {
      input.focus();
    }
  }

  function setChangeBusy(busy: boolean): void {
    changeBusy = busy;
    changeCancel.disabled = busy;
    changeReview.disabled = busy;
    changeConfirm.disabled = busy || !canConfirm;
    changeFact.readOnly = busy;
  }

  function openChange(
    mode: "correct" | "forget",
    opener: HTMLButtonElement,
  ): void {
    if (!selection?.version) {
      return;
    }

    pendingChange = { mode, note: selection };
    changeOpener = opener;
    canConfirm = true;

    const correcting = mode === "correct";
    changeTitle.textContent = correcting ? "Correct memory" : "Forget memory?";
    changeNote.textContent = correcting
      ? selection.path
      : `${selection.path} will move to EVR Memory/Archive as a recovery copy.`;
    changeCurrent.textContent = selection.fact;
    changeEditor.hidden = !correcting;
    changeFact.disabled = !correcting;
    changeFact.value = correcting ? selection.fact : "";
    changeConfirm.textContent = correcting
      ? "Save correction"
      : "Forget memory";
    changeStatus.textContent = "";
    changeReview.hidden = true;
    changeDialog.returnValue = "";
    setChangeBusy(false);
    changeDialog.showModal();

    if (correcting) {
      changeFact.focus();
    } else {
      changeCancel.focus();
    }
  }

  function sameNotePath(left: string, right: string): boolean {
    const windowsPath = (path: string): string =>
      path
        .trim()
        .replace(/\\/g, "/")
        .split("/")
        .filter((part) => part && part !== ".")
        .join("/")
        .toLowerCase();
    return windowsPath(left) === windowsPath(right);
  }

  correctButton.addEventListener("click", () =>
    openChange("correct", correctButton),
  );
  forgetButton.addEventListener("click", () =>
    openChange("forget", forgetButton),
  );
  changeCancel.addEventListener("click", () => changeDialog.close("cancelled"));

  changeDialog.addEventListener("cancel", (event) => {
    if (changeBusy) {
      event.preventDefault();
    }
  });

  changeDialog.addEventListener("close", () => {
    pendingChange = undefined;
    if (changeDialog.returnValue === "saved") {
      memoryHeading.focus();
    } else {
      changeOpener?.focus();
    }
    changeOpener = undefined;
  });

  changeReview.addEventListener("click", async () => {
    const change = pendingChange;
    if (!change || changeBusy) {
      return;
    }

    setChangeBusy(true);
    changeStatus.textContent = "Reading the latest version…";
    try {
      const catalog = await invoke<MemoryCatalog | null>("list_memories");
      const latest = catalog?.notes.find(
        (note) =>
          note.path === change.note.path &&
          note.scope.join(",") === change.note.scope.join(","),
      );

      if (latest?.version) {
        pendingChange = { mode: change.mode, note: latest };
        changeCurrent.textContent = latest.fact;
        canConfirm = true;
        changeReview.hidden = true;
        changeStatus.textContent =
          "Latest fact loaded. Review it before confirming.";
      } else {
        canConfirm = false;
        changeStatus.textContent =
          "The same editable note is unavailable. Your draft is still here.";
      }
    } catch (error: unknown) {
      changeStatus.textContent =
        typeof error === "string" ? error : "Could not load the latest note.";
    } finally {
      setChangeBusy(false);
      if (change.mode === "correct") {
        changeFact.focus();
      } else {
        changeCancel.focus();
      }
    }
  });

  changeForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const change = pendingChange;
    if (!change?.note.version || changeBusy || !canConfirm) {
      return;
    }

    const note = change.note;
    const request = { name: note.name, expectedVersion: note.version };
    setChangeBusy(true);
    changeStatus.textContent =
      change.mode === "correct" ? "Saving correction…" : "Archiving memory…";

    try {
      if (change.mode === "correct") {
        await invoke("correct_memory", { ...request, fact: changeFact.value });
        actionStatus.textContent = `Corrected ${note.name}.`;
      } else {
        const archive = await invoke<string>("forget_memory", request);
        actionStatus.textContent = `Forgot ${note.name}. Recovery copy: ${archive}`;
        if (sameNotePath(noteInput.value, note.path)) {
          noteInput.value = "";
          noteInput.dispatchEvent(new Event("input"));
          chatStatus.textContent =
            "Obsidian attachment cleared because the memory was forgotten.";
        }
      }

      changeDialog.close("saved");
      void refresh(note.path);
      checkGraphify();
    } catch (error: unknown) {
      changeStatus.textContent =
        typeof error === "string" ? error : "Could not update the memory.";
      changeReview.hidden = false;
    } finally {
      setChangeBusy(false);
    }
  });

  graphButton.addEventListener("click", () => showView("graph"));
  chatButton.addEventListener("click", () => showView("chat"));
  memoryButton.addEventListener("click", () => showView("memory"));
  historyButton.addEventListener("click", () => showView("history"));
  element<HTMLButtonElement>("#open-chat").addEventListener("click", () =>
    showView("chat"),
  );
  refreshButton.addEventListener("click", () => {
    void refresh();
    checkGraphify();
  });
  useButton.addEventListener("click", () => {
    if (selection) {
      noteInput.value = selection.path;
      noteInput.dispatchEvent(new Event("input"));
      showView("chat");
    }
  });

  return {
    openHistory(): void {
      showView("history");
    },
    openGraphMemory(path: string): void {
      showView("memory", true, path);
    },
    draftGraphQuestion(text: string, notePath: string | null): string | null {
      if (
        input.readOnly ||
        input.value.trim() ||
        noteInput.value.trim() ||
        assess.checked
      ) {
        return "Finish or clear the current Chat draft first.";
      }
      if (
        text.length > input.maxLength ||
        (notePath?.length ?? 0) > noteInput.maxLength
      ) {
        return "This draft exceeds Chat’s length limit. Shorten the question and retry.";
      }
      input.value = text;
      noteInput.value = notePath ?? "";
      noteInput.dispatchEvent(new Event("input"));
      chatStatus.textContent = "Draft ready to review and send.";
      showView("chat");
      return null;
    },
    openActivityQuestion(): void {
      showView("chat", false);
    },
    setChatBusy(busy: boolean): void {
      graphButton.disabled = busy;
      memoryButton.disabled = busy;
      historyButton.disabled = busy;
    },
    vaultChanged(): void {
      refreshGraph(true);
      ++revision;
      notes = [];
      selection = undefined;
      status.textContent = "";

      actionStatus.textContent = "";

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
      if (!graphView.hidden) refreshGraph(false);
      if (!memoryView.hidden) {
        void refresh(path);
      }
    },
  };
}
