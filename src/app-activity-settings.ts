import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type ActivitySnapshot = {
  available: boolean;
  mode: "off" | "tracking" | "paused";
  totals: { app: string; seconds: number }[];
};

function formatDuration(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return minutes > 0 ? `${minutes}m ${seconds % 60}s` : `${seconds}s`;
}

export function setupAppActivitySettings(): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const toggle = document.querySelector<HTMLButtonElement>(
    "#app-activity-toggle",
  );
  const refresh = document.querySelector<HTMLButtonElement>(
    "#app-activity-refresh",
  );
  const status = document.querySelector<HTMLParagraphElement>(
    "#app-activity-status",
  );
  const rows =
    document.querySelector<HTMLTableSectionElement>("#app-activity-rows");

  if (!dialog || !toggle || !refresh || !status || !rows) {
    throw new Error(
      "Foreground activity settings are missing a required element.",
    );
  }

  let current: ActivitySnapshot | undefined;
  let busy = false;
  let refreshQueued = false;

  const show = (snapshot: ActivitySnapshot): void => {
    current = snapshot;
    toggle.textContent = {
      off: "Start tracking",
      tracking: "Pause tracking",
      paused: "Resume tracking",
    }[snapshot.mode];

    status.textContent = snapshot.available
      ? {
          off: "Tracking is off.",
          tracking: "Tracking foreground apps.",
          paused: "Tracking paused. Totals are frozen.",
        }[snapshot.mode]
      : "Foreground app tracking is available on Windows.";

    if (snapshot.totals.length === 0) {
      const row = document.createElement("tr");
      const cell = document.createElement("td");
      cell.colSpan = 2;
      cell.textContent = "No totals yet.";
      row.append(cell);
      rows.replaceChildren(row);
      return;
    }

    rows.replaceChildren(
      ...snapshot.totals.map(({ app, seconds }) => {
        const row = document.createElement("tr");
        const name = document.createElement("th");
        name.scope = "row";
        name.textContent = app;
        const duration = document.createElement("td");
        duration.textContent = formatDuration(seconds);
        row.append(name, duration);
        return row;
      }),
    );
  };

  const synchronize = async (tracking?: boolean): Promise<void> => {
    if (busy) {
      refreshQueued = true;
      return;
    }

    busy = true;
    const previousFocus = document.activeElement;
    toggle.disabled = true;
    refresh.disabled = true;
    status.textContent =
      tracking === undefined ? "Reading totals…" : "Updating tracking…";

    try {
      const snapshot =
        tracking === undefined
          ? await invoke<ActivitySnapshot>("load_app_activity")
          : await invoke<ActivitySnapshot>("set_app_activity_tracking", {
              tracking,
            });
      show(snapshot);
    } catch (error: unknown) {
      current = undefined;
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not check foreground activity. Refresh totals to retry.";
    } finally {
      busy = false;
      toggle.disabled = !current?.available;
      refresh.disabled = false;

      if (
        dialog.open &&
        document.activeElement === document.body &&
        previousFocus instanceof HTMLButtonElement &&
        !previousFocus.disabled
      ) {
        previousFocus.focus();
      }

      if (refreshQueued) {
        refreshQueued = false;
        void synchronize();
      }
    }
  };

  toggle.addEventListener("click", () => {
    if (current?.available) {
      void synchronize(current.mode !== "tracking");
    }
  });

  refresh.addEventListener("click", () => void synchronize());

  new MutationObserver(() => {
    if (dialog.open) {
      void synchronize();
    }
  }).observe(dialog, { attributes: true, attributeFilter: ["open"] });

  void listen("evr-app-activity-changed", () => {
    if (dialog.open) {
      void synchronize();
    }
  }).catch((error: unknown) => {
    console.error("Could not listen for tray activity changes.", error);
  });
}
