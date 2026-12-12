import { invoke } from "@tauri-apps/api/core";
import { focusSettingsControl } from "./settings-navigation";

type Group = "linked" | "saved" | "routines";
type Note = {
  name: string;
  path: string;
  fact: string;
  modified_ms: number | null;
};
type Graph = {
  notes: Note[];
  pairs: [string, string][];
  export: "readable" | "missing" | "unavailable";
  unreadable_notes: number;
};
type Routine = {
  id: number;
  name: string;
  approved: boolean;
  checklist: object | null;
};
type RecordItem = {
  id: string;
  group: Group;
  title: string;
  status: string;
  detail: string;
  time: number | null;
  path: string | null;
};

const groups = [
  { id: "linked", title: "Linked memories", icon: "link" },
  { id: "saved", title: "Saved memories", icon: "note" },
  { id: "routines", title: "Routines", icon: "folder" },
] as const;

const icons = {
  link: "M10 8l4 4m-7 4l-2 2a3 3 0 004 4l5-5a3 3 0 00-4-4m0-2l5-5a3 3 0 014 4l-2 2",
  note: "M5 3h10l4 4v14H5zM8 11h8m-8 4h8",
  folder: "M3 7h7l2 2h9v11H3z",
};

const WIDTH = 580;

function element<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) throw new Error(`Missing graph workspace element ${id}.`);
  return found as T;
}

function icon(name: keyof typeof icons): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", "14");
  svg.setAttribute("height", "14");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(svg.namespaceURI!, "path");
  path.setAttribute("d", icons[name]);
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", "currentColor");
  path.setAttribute("stroke-width", "1.5");
  svg.append(path);
  return svg;
}

export function setupGraphWorkspace(
  draftQuestion: (question: string, notePath: string | null) => string | null,
  openMemory: (path: string) => void,
) {
  const view = element("graph-view");
  const viewport = element("graph-viewport");
  const space = element("graph-space");
  const plane = element("graph-plane");
  const nodes = element("graph-nodes");
  const lines = document.querySelector<SVGSVGElement>("#graph-lines")!;
  const status = element("graph-status");
  const search = element<HTMLInputElement>("graph-search");
  const filter = element<HTMLSelectElement>("graph-filter");
  const refreshButton = element<HTMLButtonElement>("graph-refresh");
  const inspector = element("graph-inspector");
  const desktop = element("graph-desktop");
  const sheet = element<HTMLDialogElement>("graph-sheet");
  const recordOpen = element<HTMLButtonElement>("graph-record-open");
  const question = element<HTMLFormElement>("graph-question");
  const questionText = element<HTMLInputElement>("graph-question-text");
  const narrow = window.matchMedia("(max-width: 46rem)");

  let records: RecordItem[] = [];
  let graph: Graph | null = null;
  let routines: Routine[] = [];
  let selected: RecordItem | undefined;
  let activeGroup: Group = "linked";
  let revision = 0;
  let height = 390;
  let zoom = 1;
  let fitted = false;
  let drag: {
    id: number;
    x: number;
    y: number;
    left: number;
    top: number;
  } | null = null;

  function sizePlane(): void {
    const width = WIDTH * zoom;
    const scaledHeight = height * zoom;
    space.style.width = `${Math.max(viewport.clientWidth, width)}px`;
    space.style.height = `${Math.max(viewport.clientHeight, scaledHeight)}px`;
    plane.style.width = `${WIDTH}px`;
    plane.style.height = `${height}px`;
    plane.style.left = `${Math.max(0, (viewport.clientWidth - width) / 2)}px`;
    plane.style.top = `${Math.max(0, (viewport.clientHeight - scaledHeight) / 2)}px`;
    plane.style.transform = `scale(${zoom})`;
  }

  function fit(): void {
    if (!viewport.clientWidth || !viewport.clientHeight) return;
    zoom = Math.max(
      0.3,
      Math.min(
        1.2,
        viewport.clientWidth / WIDTH,
        viewport.clientHeight / height,
      ),
    );
    sizePlane();
    viewport.scrollTo(0, 0);
    fitted = true;
  }

  function zoomBy(factor: number): void {
    const x =
      (viewport.scrollLeft + viewport.clientWidth / 2 - plane.offsetLeft) /
      zoom;
    const y =
      (viewport.scrollTop + viewport.clientHeight / 2 - plane.offsetTop) / zoom;
    zoom = Math.max(0.3, Math.min(2.5, zoom * factor));
    sizePlane();
    viewport.scrollTo(
      x * zoom + plane.offsetLeft - viewport.clientWidth / 2,
      y * zoom + plane.offsetTop - viewport.clientHeight / 2,
    );
  }

  function closeSheet(): void {
    if (sheet.open) sheet.close();
  }

  function placeInspector(): void {
    if (narrow.matches) sheet.append(inspector);
    else {
      closeSheet();
      desktop.prepend(inspector);
    }
    sizePlane();
  }

  function renderInspector(): void {
    const record = selected;
    const category = groups.find((group) => group.id === record?.group);
    element("graph-record-category").textContent = category?.title ?? "";
    element("graph-record-title").textContent =
      record?.title ?? "EVR workspace";
    element("graph-record-status").textContent = record?.status ?? "Local";
    element("graph-record-date").textContent =
      record?.time != null
        ? `Edited ${new Date(record.time).toLocaleDateString()}`
        : "";
    recordOpen.hidden = !record;
    element("graph-ask-record").hidden = !record;
    element("graph-feature").hidden = Boolean(record);
    element("graph-metrics").hidden = Boolean(record);

    const context = element("graph-question-context");
    context.textContent = record?.title ?? "General Chat";
    context.title = context.textContent;

    const notes = graph?.notes ?? [];
    const related = record?.path
      ? (graph?.pairs ?? []).filter((pair) => pair.includes(record.path!))
      : [];
    const list = [
      ["Approved memories", notes.length],
      [
        record?.path ? "Links for this note" : "Verified links",
        record?.path ? related.length : (graph?.pairs.length ?? 0),
      ],
      [
        "Approved routines",
        routines.filter((routine) => routine.approved).length,
      ],
      [
        "Routines with a checklist",
        routines.filter((routine) => routine.checklist !== null).length,
      ],
    ] as const;
    element("graph-metrics").replaceChildren(
      ...list.map(([label, value]) => {
        const row = document.createElement("div");
        const term = document.createElement("dt");
        const number = document.createElement("dd");
        term.textContent = label;
        number.textContent = String(value);
        row.append(term, number);
        return row;
      }),
    );

    const dates = Array.from({ length: 7 }, (_, index) => {
      const day = new Date();
      day.setDate(day.getDate() - 6 + index);
      return day.toDateString();
    });
    const edits = dates.map(
      (date) =>
        notes.filter(
          (note) =>
            note.modified_ms !== null &&
            new Date(note.modified_ms).toDateString() === date,
        ).length,
    );
    element("graph-edits").textContent = String(
      edits.reduce((total, count) => total + count, 0),
    );
    element("graph-today").textContent = `${edits[6]} today`;
    const chart = element("graph-chart");
    chart.setAttribute(
      "aria-label",
      dates.map((date, i) => `${date}: ${edits[i]} edited`).join(", "),
    );
    chart.replaceChildren(
      ...edits.map((count, i) => {
        const dotColumn = document.createElement("span");
        dotColumn.style.height = `${count ? 6 + (38 * count) / Math.max(...edits, 1) : 0}px`;
        dotColumn.title = `${dates[i]}: ${count} edited`;
        return dotColumn;
      }),
    );

    const insight = element("graph-insight");
    const detail = record?.detail ?? "";
    const neighbors = notes.filter(
      (note) =>
        note.path !== record?.path &&
        related.some((pair) => pair.includes(note.path)),
    );
    insight.textContent = [
      detail,
      neighbors.length
        ? `Linked memories: ${neighbors.map((note) => note.name).join(", ")}`
        : "",
    ]
      .filter(Boolean)
      .join("\n\n");
    insight.hidden = !insight.textContent;
  }

  function render(): void {
    const focusedKey =
      document.activeElement instanceof HTMLButtonElement
        ? document.activeElement.dataset.graphKey
        : undefined;
    const term = search.value.trim().toLocaleLowerCase();
    const visible = records.filter(
      (record) =>
        (filter.value === "all" || record.group === filter.value) &&
        record.title.toLocaleLowerCase().includes(term),
    );
    if (!visible.some((record) => record.group === activeGroup)) {
      activeGroup = visible[0]?.group ?? activeGroup;
    }
    if (selected && !visible.some((record) => record.id === selected?.id)) {
      selected = undefined;
      closeSheet();
    }

    const branch = visible.filter((record) => record.group === activeGroup);
    const displayed = branch.slice(0, 60);
    height = Math.max(390, displayed.length * 48 + 45);
    const middle = height / 2;
    const first = middle - (displayed.length - 1) * 24;

    nodes.replaceChildren();
    lines.replaceChildren();
    lines.setAttribute("viewBox", `0 0 ${WIDTH} ${height}`);

    const connect = (
      x: number,
      y: number,
      endX: number,
      endY: number,
      style: string,
    ) => {
      const line = document.createElementNS(lines.namespaceURI!, "path");
      const center = (x + endX) / 2;
      line.setAttribute(
        "d",
        `M${x},${y} C${center},${y} ${center},${endY} ${endX},${endY}`,
      );
      if (style) line.setAttribute("class", style);
      lines.append(line);
    };

    const node = (
      key: string,
      title: string,
      style: string,
      x: number,
      y: number,
      pressed: boolean,
      activate: () => void,
      badge?: string,
      symbol?: keyof typeof icons,
    ) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = `graph-node ${style}`;
      button.dataset.graphKey = key;
      button.title = badge ? `${title} · ${badge}` : title;
      button.setAttribute("aria-pressed", String(pressed));
      button.style.left = `${x}px`;
      button.style.top = `${y}px`;
      if (symbol) {
        const mark = document.createElement("em");
        mark.append(icon(symbol));
        button.append(mark);
      }
      const label = document.createElement("span");
      label.className = "node-label";
      label.textContent = title;
      button.append(label);
      if (badge) {
        const chip = document.createElement("span");
        chip.className = "graph-badge";
        chip.textContent = badge;
        button.append(chip);
      }
      button.addEventListener("click", activate);
      nodes.append(button);
      if (focusedKey === key) button.focus({ preventScroll: true });
    };

    node("root", "EVR", "root", 75, middle, !selected, () => {
      selected = undefined;
      closeSheet();
      render();
    });
    groups.forEach((group, index) => {
      const y = middle + (index - 1) * 63;
      const current = group.id === activeGroup;
      const count = visible.filter(
        (record) => record.group === group.id,
      ).length;
      connect(118, middle, 161, y, current ? "picked" : "");
      node(
        group.id,
        group.title,
        "category",
        231,
        y,
        current,
        () => {
          if (!count) return;
          activeGroup = group.id;
          if (selected?.group !== group.id) {
            selected = undefined;
          }
          render();
        },
        String(count),
        group.icon,
      );

      if (current) {
        displayed.forEach((record, i) => {
          const yy = first + i * 48;
          const picked = record.id === selected?.id;
          connect(301, y, 368, yy, picked ? "picked" : "lit");
          node(
            record.id,
            record.title,
            "record",
            457,
            yy,
            picked,
            () => {
              selected = record;
              render();
              if (narrow.matches && !sheet.open) sheet.showModal();
            },
            record.status,
          );
        });
      }
    });

    const selectedPath = selected?.path;
    let visibleLinks = 0;

    if (selectedPath) {
      const origin = displayed.findIndex(
        (record) => record.path === selectedPath,
      );

      if (origin !== -1) {
        const linkedPaths = new Set<string>();

        for (const [left, right] of graph?.pairs ?? []) {
          if (left === selectedPath) linkedPaths.add(right);
          if (right === selectedPath) linkedPaths.add(left);
        }

        displayed.forEach((record, index) => {
          if (!record.path || !linkedPaths.has(record.path)) return;

          const start = first + origin * 48;
          const end = first + index * 48;
          const edge = document.createElementNS(lines.namespaceURI!, "path");
          edge.setAttribute(
            "d",
            `M548,${start} C578,${start} 578,${end} 548,${end}`,
          );
          edge.setAttribute("class", "verified-link");
          lines.append(edge);
          visibleLinks += 1;
        });
      }
    }

    const exportStatus =
      graph?.export === "readable"
        ? "Local Graphify export"
        : graph?.export === "missing"
          ? "Graphify export missing"
          : graph?.export === "unavailable"
            ? "Graphify export unavailable"
            : "";
    status.textContent = [
      visible.length
        ? `${visible.length} matching records`
        : term
          ? "No matching records"
          : "Save a memory or add a routine to start",
      exportStatus,
      visibleLinks ? "Dashed arcs show verified links" : "",
      graph?.unreadable_notes
        ? `${graph.unreadable_notes} unreadable notes`
        : "",
      branch.length > displayed.length
        ? `Showing ${displayed.length}; search for more`
        : "",
    ]
      .filter(Boolean)
      .join(" · ");

    renderInspector();
    sizePlane();
  }

  async function refresh(reset = false): Promise<void> {
    const request = ++revision;
    if (reset) {
      graph = null;
      selected = undefined;
      records = [];
      questionText.value = "";
      closeSheet();
      render();
    }
    if (view.hidden) return;

    status.textContent = "Reading the workspace…";
    refreshButton.disabled = true;

    const [memoryResult, routineResult] = await Promise.allSettled([
      invoke<Graph | null>("load_workspace_graph"),
      invoke<Routine[]>("load_folder_routines"),
    ]);
    if (request !== revision) return;

    refreshButton.disabled = false;
    graph = memoryResult.status === "fulfilled" ? memoryResult.value : null;
    routines = routineResult.status === "fulfilled" ? routineResult.value : [];
    const linkedPaths = new Set((graph?.pairs ?? []).flat());

    records = [
      ...(graph?.notes ?? []).map(
        (note): RecordItem => ({
          id: `note:${note.path}`,
          group: linkedPaths.has(note.path) ? "linked" : "saved",
          title: note.name.replace(/-/g, " "),
          status: linkedPaths.has(note.path) ? "Linked" : "Saved",
          detail: note.fact,
          time: note.modified_ms,
          path: note.path,
        }),
      ),
      ...routines.map(
        (routine): RecordItem => ({
          id: `routine:${routine.id}`,
          group: "routines",
          title: routine.name,
          status: routine.approved ? "Approved" : "Revoked",
          detail: routine.checklist
            ? "This routine includes an Obsidian checklist."
            : "This routine opens a saved folder.",
          time: null,
          path: null,
        }),
      ),
    ];
    selected = records.find((record) => record.id === selected?.id);
    if (!selected) closeSheet();

    render();
    if (!fitted) fit();
    if (
      memoryResult.status === "rejected" ||
      routineResult.status === "rejected"
    ) {
      status.textContent +=
        " · Some records could not load. Use Refresh to retry.";
    } else if (!graph) {
      status.textContent += " · Choose a vault in Settings to add memories.";
    }
  }

  element("graph-zoom-out").addEventListener("click", () => zoomBy(1 / 1.2));
  element("graph-zoom-in").addEventListener("click", () => zoomBy(1.2));
  element("graph-fit").addEventListener("click", fit);
  refreshButton.addEventListener("click", () => void refresh());
  search.addEventListener("input", render);
  filter.addEventListener("change", render);
  narrow.addEventListener("change", placeInspector);
  new ResizeObserver(sizePlane).observe(viewport);
  element("graph-close-sheet").addEventListener("click", closeSheet);
  element("graph-ask-record").addEventListener("click", () => {
    closeSheet();
    questionText.focus();
  });

  questionText.addEventListener("input", () => {
    element("graph-question-status").textContent = "";
  });
  element("connection-settings").addEventListener(
    "close",
    () => void refresh(),
  );

  viewport.addEventListener("pointerdown", (event) => {
    if (
      event.button !== 0 ||
      (event.target instanceof Element && event.target.closest("button"))
    )
      return;
    drag = {
      id: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      left: viewport.scrollLeft,
      top: viewport.scrollTop,
    };
    viewport.setPointerCapture(event.pointerId);
    viewport.setAttribute("data-dragging", "");
  });
  viewport.addEventListener("pointermove", (event) => {
    if (drag?.id !== event.pointerId) return;
    viewport.scrollTo(
      drag.left + drag.x - event.clientX,
      drag.top + drag.y - event.clientY,
    );
  });
  viewport.addEventListener("lostpointercapture", () => {
    drag = null;
    viewport.removeAttribute("data-dragging");
  });

  recordOpen.addEventListener("click", () => {
    if (!selected) return;
    closeSheet();
    if (selected.path) openMemory(selected.path);
    else if (!element<HTMLButtonElement>("connection-open").disabled) {
      focusSettingsControl(element<HTMLButtonElement>("routine-refresh"));
    }
  });

  question.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = questionText.value.trim();
    if (!text) return;

    const record = selected;
    const draft =
      record && !record.path
        ? `About my saved routine "${record.title}" (${record.status}): ${text}`
        : text;

    const error = draftQuestion(draft, record?.path ?? null);
    element("graph-question-status").textContent = error ?? "";
    if (!error) questionText.value = "";
  });

  placeInspector();
  return { refresh };
}
