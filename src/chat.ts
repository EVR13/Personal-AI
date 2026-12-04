import { invoke } from "@tauri-apps/api/core";

export function setupChat(): void {
  const form = document.querySelector<HTMLFormElement>("#chat-form");
  const messageInput =
    document.querySelector<HTMLTextAreaElement>("#chat-message");
  const sendButton = document.querySelector<HTMLButtonElement>("#chat-send");
  const status = document.querySelector<HTMLParagraphElement>("#chat-status");
  const reply = document.querySelector<HTMLParagraphElement>("#chat-reply");

  if (!form || !messageInput || !sendButton || !status || !reply) {
    throw new Error("The local chat form is missing a required element.");
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (sendButton.disabled) {
      return;
    }

    const message = messageInput.value.trim();
    if (!message) {
      status.textContent = "Enter a message first.";
      messageInput.focus();
      return;
    }

    sendButton.disabled = true;
    messageInput.readOnly = true;
    reply.hidden = true;
    status.textContent = "Waiting for LM Studio…";

    try {
      reply.textContent = await invoke<string>("send_chat", { message });
      reply.hidden = false;
      messageInput.value = "";
      status.textContent = "Reply received.";
    } catch (error: unknown) {
      status.textContent =
        typeof error === "string"
          ? error
          : "Could not send the message. Try again.";
    } finally {
      sendButton.disabled = false;
      messageInput.readOnly = false;
      if (document.activeElement === document.body) {
        messageInput.focus();
      }
    }
  });
}
