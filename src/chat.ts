import { Channel, invoke } from "@tauri-apps/api/core";

type ChatEvent =
  | { kind: "started"; id: number }
  | { kind: "text"; text: string };

export function setupChat(): void {
  const form = document.querySelector<HTMLFormElement>("#chat-form");
  const messageInput =
    document.querySelector<HTMLTextAreaElement>("#chat-message");
  const sendButton = document.querySelector<HTMLButtonElement>("#chat-send");

  const stopButton = document.querySelector<HTMLButtonElement>("#chat-stop");

  const status = document.querySelector<HTMLParagraphElement>("#chat-status");
  const reply = document.querySelector<HTMLParagraphElement>("#chat-reply");

  if (
    !form ||
    !messageInput ||
    !sendButton ||
    !stopButton ||
    !status ||
    !reply
  ) {
    throw new Error("The local chat form is missing a required element.");
  }

  let activeRequestId: number | null = null;
  let stopping = false;

  stopButton.addEventListener("click", async () => {
    const requestId = activeRequestId;
    if (requestId === null || stopButton.disabled) {
      return;
    }

    stopping = true;
    stopButton.disabled = true;
    status.textContent = "Stopping…";

    try {
      const accepted = await invoke<boolean>("stop_chat", { requestId });
      if (!accepted && activeRequestId === requestId) {
        status.textContent = "Finishing reply…";
      }
    } catch (error: unknown) {
      if (activeRequestId === requestId) {
        stopping = false;
        stopButton.disabled = false;
        status.textContent =
          typeof error === "string"
            ? error
            : "Could not stop the reply. Try again.";
      }
    }
  });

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
    reply.textContent = "";
    reply.hidden = true;
    status.textContent = "Waiting for LM Studio…";

    let acceptingChunks = true;

    try {
      const onEvent = new Channel<ChatEvent>((event) => {
        if (!acceptingChunks) {
          return;
        }

        if (event.kind === "started") {
          activeRequestId = event.id;
          stopButton.disabled = false;
          return;
        }

        reply.append(event.text);
        if (reply.hidden) {
          reply.hidden = false;
          if (!stopping) {
            status.textContent = "EVR is replying…";
          }
        }
      });

      const completedReply = await invoke<string | null>("send_chat", {
        message,
        onEvent,
      });

      if (completedReply === null) {
        status.textContent = reply.hidden
          ? "Stopped."
          : "Stopped. Partial reply shown.";
        return;
      }

      reply.textContent = completedReply;
      reply.hidden = false;
      messageInput.value = "";
      status.textContent = "Reply received.";
    } catch (error: unknown) {
      const message =
        typeof error === "string" ? error : "Could not get a reply. Try again.";
      status.textContent = reply.hidden
        ? message
        : `${message} Partial reply shown.`;
    } finally {
      acceptingChunks = false;
      activeRequestId = null;
      stopping = false;
      stopButton.disabled = true;
      sendButton.disabled = false;
      messageInput.readOnly = false;
      if (document.activeElement === document.body) {
        messageInput.focus();
      }
    }
  });
}
