import { getVersion } from "@tauri-apps/api/app";
import { setupActivityQuestions } from "./activity-questions";
import { setupAppActivitySettings } from "./app-activity-settings";
import { setupChat } from "./chat";
import { setupFolderRoutines } from "./folder-routines";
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
  const workspace = setupWorkspace();
  setupStartupSettings();
  setupAppActivitySettings();
  setupFolderRoutines();
  const reviewPreferences = setupResponsePreferences();
  const suggestions = setupMemorySuggestions(
    workspace.memorySaved,
    reviewPreferences,
  );
  setupChat(workspace.setChatBusy, suggestions);
  setupActivityQuestions(workspace.openActivityQuestion);
  setupVaultSettings(
    workspace.vaultChanged,
    workspace.memorySaved,
    suggestions.setVault,
  );
});
