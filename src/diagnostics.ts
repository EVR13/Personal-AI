import { invoke } from "@tauri-apps/api/core";
import { focusSettingsControl } from "./settings-navigation";

type Area = "settings" | "lm_studio" | "vault" | "graphify";
type Level = "ready" | "info" | "review";

type Finding = {
  area: Area;
  level: Level;
  detail: string;
  suggestion: string | null;
  improvement: {
    title: string;
    evidence: string;
    proposal: string;
  } | null;
};

const AREA_NAMES: Record<Area, string> = {
  settings: "EVR settings",
  lm_studio: "LM Studio",
  vault: "Obsidian vault",
  graphify: "Graphify",
};

const LEVEL_NAMES: Record<Level, string> = {
  ready: "Ready",
  info: "Information",
  review: "Needs review",
};

const REVIEW_TARGETS: Partial<
  Record<Area, { label: string; selector: string }>
> = {
  lm_studio: {
    label: "Review LM Studio settings",
    selector: "#connection-port",
  },
  vault: { label: "Review vault selection", selector: "#vault-choose" },
  graphify: {
    label: "Review Graphify settings",
    selector: "#vault-graphify-rebuild > summary",
  },
};

function renderFinding(finding: Finding): HTMLLIElement {
  const item = document.createElement("li");
  const title = document.createElement("h4");
  title.textContent = `${AREA_NAMES[finding.area]} · ${LEVEL_NAMES[finding.level]}`;

  const detail = document.createElement("p");
  detail.textContent = finding.detail;
  item.append(title, detail);

  if (!finding.suggestion) return item;

  const suggestion = document.createElement("p");
  suggestion.textContent = finding.suggestion;
  item.append(suggestion);

  const target = REVIEW_TARGETS[finding.area];
  if (target) {
    const review = document.createElement("button");
    review.type = "button";
    review.textContent = target.label;
    review.addEventListener("click", () => {
      const destination = document.querySelector<HTMLElement>(target.selector);
      if (!destination) return;
      if (destination.parentElement instanceof HTMLDetailsElement) {
        destination.parentElement.open = true;
      }
      focusSettingsControl(destination);
    });
    item.append(review);
  }

  if (finding.improvement) {
    const review = document.createElement("details");
    const summary = document.createElement("summary");
    summary.textContent = "Review EVR improvement";

    const title = document.createElement("h4");
    title.textContent = finding.improvement.title;

    const evidence = document.createElement("p");
    evidence.textContent = finding.improvement.evidence;

    const proposal = document.createElement("p");
    proposal.textContent = finding.improvement.proposal;

    review.append(summary, title, evidence, proposal);
    item.append(review);
  }

  return item;
}

export function setupDiagnostics(): void {
  const dialog = document.querySelector<HTMLDialogElement>(
    "#connection-settings",
  );
  const run = document.querySelector<HTMLButtonElement>("#diagnostics-run");
  const status = document.querySelector<HTMLParagraphElement>(
    "#diagnostics-status",
  );
  const results = document.querySelector<HTMLUListElement>(
    "#diagnostics-results",
  );

  if (!dialog || !run || !status || !results) {
    throw new Error("Diagnostic settings are missing a required element.");
  }

  let revision = 0;

  run.addEventListener("click", async () => {
    if (!dialog.open || run.getAttribute("aria-disabled") === "true") return;

    const request = ++revision;
    run.setAttribute("aria-disabled", "true");
    status.textContent = "Checking saved settings and local services…";
    results.hidden = true;
    results.replaceChildren();

    try {
      const findings = await invoke<Finding[]>("run_diagnostics");
      if (request !== revision || !dialog.open) return;

      results.replaceChildren(...findings.map(renderFinding));
      results.hidden = false;

      const needsReview = findings.filter(
        (finding) => finding.level === "review",
      ).length;
      status.textContent = needsReview
        ? `Checks complete. ${needsReview} ${needsReview === 1 ? "item needs" : "items need"} review.`
        : "Checks complete.";

      const improvements = findings.filter(
        (finding) => finding.improvement !== null,
      ).length;
      if (improvements > 0) {
        status.textContent += ` ${improvements} EVR ${improvements === 1 ? "improvement" : "improvements"} to review.`;
      }
    } catch (error: unknown) {
      if (request === revision && dialog.open) {
        status.textContent =
          typeof error === "string"
            ? error
            : "Could not complete diagnostics. Try Run diagnostics again.";
      }
    } finally {
      if (request === revision) run.removeAttribute("aria-disabled");
    }
  });

  dialog.addEventListener("close", () => {
    revision += 1;
    run.removeAttribute("aria-disabled");
    status.textContent = "";
    results.hidden = true;
    results.replaceChildren();
  });
}
