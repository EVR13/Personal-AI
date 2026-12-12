const SECTIONS = {
  model: ["connection-form", "response-preferences-form"],
  memory: ["vault-settings"],
  windows: ["windows-startup-settings", "app-activity-settings"],
  routines: ["routine-settings"],
  diagnostics: ["diagnostics-settings"],
} as const;

type Category = keyof typeof SECTIONS;

function isCategory(value: string | undefined): value is Category {
  return (
    value !== undefined && Object.prototype.hasOwnProperty.call(SECTIONS, value)
  );
}

function showCategory(
  dialog: HTMLDialogElement,
  category: Category,
): HTMLButtonElement | null {
  dialog
    .querySelectorAll<HTMLElement>("[data-settings-category]")
    .forEach((panel) => {
      panel.hidden = panel.dataset.settingsCategory !== category;
    });

  const buttons = dialog.querySelectorAll<HTMLButtonElement>(
    "[data-settings-nav]",
  );
  let selected: HTMLButtonElement | null = null;
  buttons.forEach((button) => {
    const active = button.dataset.settingsNav === category;
    button.setAttribute("aria-pressed", String(active));
    if (active) selected = button;
  });

  if (dialog.dataset.activeCategory !== category) {
    dialog.dataset.activeCategory = category;
    dialog.querySelector<HTMLElement>("#settings-content")?.scrollTo(0, 0);
  }
  return selected;
}

export function focusSettingsControl(target: HTMLElement): void {
  const dialog = target.closest<HTMLDialogElement>("#connection-settings");
  const category = target.closest<HTMLElement>("[data-settings-category]")
    ?.dataset.settingsCategory;
  if (!dialog || !isCategory(category)) return;

  const close = dialog.querySelector<HTMLButtonElement>("#connection-close");
  if (dialog.open && close?.disabled) return;

  const selected = showCategory(dialog, category);
  if (!dialog.open) dialog.showModal();
  target.focus();
  if (document.activeElement !== target) selected?.focus();
}

export function setupSettingsNavigation(): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const close = dialog?.querySelector<HTMLButtonElement>("#connection-close");
  if (!dialog || !close) throw new Error("Settings navigation is incomplete.");

  for (const [category, ids] of Object.entries(SECTIONS)) {
    for (const id of ids) {
      const panel = dialog.querySelector<HTMLElement>(`#${id}`);
      if (!panel) throw new Error(`Missing Settings section: ${id}.`);
      panel.dataset.settingsCategory = category;
    }
  }

  const buttons = dialog.querySelectorAll<HTMLButtonElement>(
    "[data-settings-nav]",
  );
  buttons.forEach((button) => {
    const category = button.dataset.settingsNav;
    if (!isCategory(category)) throw new Error("Unknown Settings category.");

    button.addEventListener("click", () => {
      if (!close.disabled) showCategory(dialog, category);
    });
  });

  const syncLock = (): void => {
    buttons.forEach((button) => {
      button.disabled = close.disabled;
    });
  };

  new MutationObserver(syncLock).observe(close, {
    attributes: true,
    attributeFilter: ["disabled"],
  });

  syncLock();
  showCategory(dialog, "model");
}
