import { getVersion } from "@tauri-apps/api/app";

import { setupChat } from "./chat";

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
  setupChat(workspace.setChatBusy);
  setupVaultSettings(workspace.vaultChanged, workspace.memorySaved);
});
