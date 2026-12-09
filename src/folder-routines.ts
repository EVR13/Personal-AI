import { invoke } from "@tauri-apps/api/core";

type FolderRoutine = {
  id: number;
  name: string;
  folder: string;
  approved: boolean;
};

export function setupFolderRoutines(): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const fields = document.querySelector<HTMLFieldSetElement>("#routine-fields");
  const nameInput = document.querySelector<HTMLInputElement>("#routine-name");
  const folder =
    document.querySelector<HTMLParagraphElement>("#routine-folder");
  const choose = document.querySelector<HTMLButtonElement>("#routine-choose");
  const approve = document.querySelector<HTMLButtonElement>("#routine-approve");
  const refresh = document.querySelector<HTMLButtonElement>("#routine-refresh");
  const list = document.querySelector<HTMLUListElement>("#routine-list");
  const status =
    document.querySelector<HTMLParagraphElement>("#routine-status");

  if (
    !dialog ||
    !fields ||
    !nameInput ||
    !folder ||
    !choose ||
    !approve ||
    !refresh ||
    !list ||
    !status
  ) {
    throw new Error("Folder routines is missing a required element.");
  }

  const folderHint = "Choose a folder to open in File Explorer.";
  let selectedFolder: string | null = null;
  let routines: FolderRoutine[] = [];
  let busy = false;

  const perform = async (
    pending: string,
    action: () => Promise<string>,
  ): Promise<void> => {
    if (busy) {
      return;
    }

    const previousFocus = document.activeElement;
    busy = true;
    fields.disabled = true;
    status.textContent = pending;

    try {
      status.textContent = await action();
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not complete the routine action.";
    } finally {
      busy = false;
      fields.disabled = false;
      approve.disabled = selectedFolder === null;

      if (dialog.open && document.activeElement === document.body) {
        if (
          previousFocus instanceof HTMLElement &&
          previousFocus.isConnected &&
          !previousFocus.matches(":disabled")
        ) {
          previousFocus.focus();
        } else {
          nameInput.focus();
        }
      }
    }
  };

  const renderRoutines = (): void => {
    list.replaceChildren();

    if (routines.length === 0) {
      const empty = document.createElement("li");
      empty.textContent = "No saved folder routines.";
      list.append(empty);
      return;
    }

    for (const routine of routines) {
      const item = document.createElement("li");
      const name = document.createElement("strong");
      name.textContent = routine.name;

      const target = document.createElement("p");
      target.textContent = `Open in File Explorer: ${routine.folder}`;

      const approval = document.createElement("p");
      approval.textContent = routine.approved ? "Approved" : "Approval revoked";

      const button = document.createElement("button");
      button.type = "button";
      button.textContent = routine.approved
        ? "Revoke approval"
        : "Approve again";
      button.setAttribute(
        "aria-label",
        `${button.textContent} for ${routine.name}`,
      );
      button.addEventListener("click", () => {
        void perform("Updating approval…", async () => {
          const updated = await invoke<FolderRoutine>(
            "set_folder_routine_approval",
            {
              id: routine.id,
              approved: !routine.approved,
            },
          );
          routines = routines.map((saved) =>
            saved.id === updated.id ? updated : saved,
          );
          renderRoutines();
          return updated.approved ? "Routine approved." : "Approval revoked.";
        });
      });

      const actions = document.createElement("div");
      actions.className = "button-group";

      if (routine.approved) {
        const run = document.createElement("button");
        run.type = "button";
        run.className = "primary";
        run.textContent = "Run";
        run.setAttribute("aria-label", `Run ${routine.name}`);
        run.addEventListener("click", () => {
          void perform("Opening the saved folder…", async () => {
            await invoke<void>("run_folder_routine", { id: routine.id });
            return `Requested File Explorer to open ${routine.name}.`;
          });
        });
        actions.append(run);
      }

      actions.append(button);
      item.append(name, target, approval, actions);
      list.append(item);
    }
  };

  const loadRoutines = (): void => {
    void perform("Loading saved routines…", async () => {
      routines = await invoke<FolderRoutine[]>("load_folder_routines");
      renderRoutines();
      return "";
    });
  };

  choose.addEventListener("click", () => {
    void perform("Choose the folder for this routine…", async () => {
      const selection = await invoke<string | null>("choose_routine_folder");
      if (selection === null) {
        return "Folder selection canceled.";
      }
      selectedFolder = selection;
      folder.textContent = selection;
      return "Review the folder path, then approve the routine.";
    });
  });

  approve.addEventListener("click", () => {
    const target = selectedFolder;
    if (target === null || !nameInput.reportValidity()) {
      return;
    }

    const name = nameInput.value;
    void perform("Saving routine approval…", async () => {
      const saved = await invoke<FolderRoutine>("approve_folder_routine", {
        name,
        folder: target,
      });
      routines.push(saved);
      renderRoutines();
      nameInput.value = "";
      selectedFolder = null;
      folder.textContent = folderHint;
      return "Routine approved and saved.";
    });
  });

  refresh.addEventListener("click", loadRoutines);
  loadRoutines();
}
