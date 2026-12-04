import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

import { setupChat } from "./chat";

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

let greetInputEl: HTMLInputElement | null;
let greetMsgEl: HTMLElement | null;

async function greet() {
  if (greetMsgEl && greetInputEl) {
    // Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
    greetMsgEl.textContent = await invoke("greet", {
      name: greetInputEl.value,
    });
  }
}

window.addEventListener("DOMContentLoaded", () => {
  greetInputEl = document.querySelector("#greet-input");
  greetMsgEl = document.querySelector("#greet-msg");
  void showAppVersion();
  setupChat();
  document.querySelector("#greet-form")?.addEventListener("submit", (e) => {
    e.preventDefault();
    greet();
  });
});
