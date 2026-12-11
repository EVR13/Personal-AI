import { getVersion } from "@tauri-apps/api/app";
import { setupActivityQuestions } from "./activity-questions";
import { setupAppActivitySettings } from "./app-activity-settings";
import { setupChat } from "./chat";
import { setupDiagnostics } from "./diagnostics";
import { setupFolderRoutines } from "./folder-routines";
import { setupGraphWorkspace } from "./graph-workspace";
import { setupMemorySuggestions } from "./memory-suggestions";
import { setupResponsePreferences } from "./response-preferences";
import { setupStartupSettings } from "./startup-settings";
import { setupVaultSettings } from "./vault-settings";
import { setupWorkspace } from "./workspace";

async function showAppVersion(): Promise<void> {
  const versionLabel =
    document.querySelector<HTMLParagraphElement>("#app-version");
  if (!versionLabel) {
    return;
  }

  try {
    const version = await getVersion();
    versionLabel.textContent = `Version ${version}`;
  } catch (error) {
    versionLabel.textContent = "App version unavailable";
    console.error("Could not read the EVR version", error);
  }
}

window.addEventListener("DOMContentLoaded", () => {
  void showAppVersion();
  const workspace = setupWorkspace(
    () => void refreshGraphify(),
    (reset) => void dashboard.refresh(reset),
  );
  const dashboard = setupGraphWorkspace(
    workspace.draftGraphQuestion,
    workspace.openGraphMemory,
  );
  const onMemorySaved = (path: string): void => {
    workspace.memorySaved(path);
    void refreshGraphify();
  };

  setupStartupSettings();
  setupAppActivitySettings();
  setupFolderRoutines();
  setupDiagnostics();
  const reviewPreferences = setupResponsePreferences();
  const suggestions = setupMemorySuggestions(onMemorySaved, reviewPreferences);
  setupChat(workspace.setChatBusy, suggestions);
  setupActivityQuestions(workspace.openActivityQuestion);

  const refreshGraphify = setupVaultSettings(
    workspace.vaultChanged,
    onMemorySaved,
    suggestions.setVault,
  );

  void dashboard.refresh();
});
