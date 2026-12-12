import { Channel, invoke } from "@tauri-apps/api/core";
import { setupConnectionSettings } from "./connection-settings";
import type { MemorySuggestion } from "./memory-suggestions";

type TokenUsage = { prompt_tokens: number; completion_tokens: number };

type PreferenceReviewed = {
  kind: "preference_reviewed";
  suggestion: MemorySuggestion | null;
  usage: TokenUsage | null;
  unavailable: boolean;
};

type ChatEvent =
  | { kind: "started"; id: number }
  | { kind: "text"; text: string }
  | PreferenceReviewed
  | { kind: "learning_finished"; path: string | null; status: string };

type ChatReply = {
  content: string;
  usage: TokenUsage | null;
  source: { path: string; truncated: boolean } | null;
  previous_reply: { truncated: boolean } | null;
  memory_sources: { path: string; via_graphify: boolean }[];
  memory_suggestion: MemorySuggestion | null;
  preference_check_pending: boolean;
  learning_pending: boolean;
};

export function setupChat(
  setChatBusy: (busy: boolean) => void,
  suggestions: {
    clear: () => void;
    offer: (suggestion: MemorySuggestion | null) => void;
  },
  onLearningFinished: (path: string | null) => void,
): void {
  const form = document.querySelector<HTMLFormElement>("#chat-form");
  const messageInput =
    document.querySelector<HTMLTextAreaElement>("#chat-message");

  const noteInput = document.querySelector<HTMLInputElement>("#chat-note");

  const assessInput = document.querySelector<HTMLInputElement>("#chat-assess");

  const attachment =
    document.querySelector<HTMLDetailsElement>("#chat-attachment");
  const attachmentLabel = document.querySelector<HTMLSpanElement>(
    "#chat-attachment-label",
  );
  const clearNote =
    document.querySelector<HTMLButtonElement>("#chat-note-clear");

  const sendButton = document.querySelector<HTMLButtonElement>("#chat-send");

  const stopButton = document.querySelector<HTMLButtonElement>("#chat-stop");

  const status = document.querySelector<HTMLParagraphElement>("#chat-status");
  const transcript = document.querySelector<HTMLElement>("#chat-transcript");
  const empty = document.querySelector<HTMLElement>("#chat-empty");
  const turn = document.querySelector<HTMLElement>("#chat-turn");
  const prompt = document.querySelector<HTMLParagraphElement>("#chat-prompt");
  const answer = document.querySelector<HTMLElement>("#chat-answer");
  const reply = document.querySelector<HTMLParagraphElement>("#chat-reply");

  const source = document.querySelector<HTMLParagraphElement>("#chat-source");

  if (
    !form ||
    !messageInput ||
    !noteInput ||
    !assessInput ||
    !attachment ||
    !attachmentLabel ||
    !clearNote ||
    !sendButton ||
    !stopButton ||
    !status ||
    !transcript ||
    !empty ||
    !turn ||
    !prompt ||
    !answer ||
    !reply ||
    !source
  ) {
    throw new Error("The local chat form is missing a required element.");
  }

  const setConnectionBusy = setupConnectionSettings(sendButton);

  const updateAttachment = (): void => {
    const path = noteInput.value.trim();
    attachmentLabel.textContent = path
      ? `Obsidian note · ${path}`
      : "Add Obsidian note";
    attachmentLabel.title = path;
    clearNote.disabled = noteInput.readOnly || !path;
  };

  noteInput.addEventListener("input", updateAttachment);
  clearNote.addEventListener("click", () => {
    noteInput.value = "";

    attachment.open = false;
    updateAttachment();
    messageInput.focus();
  });
  updateAttachment();

  let activeRequestId: number | null = null;
  let stopping = false;
  let latestTurn = 0;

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

  messageInput.addEventListener("keydown", (event) => {
    if (
      event.key !== "Enter" ||
      event.shiftKey ||
      event.ctrlKey ||
      event.altKey ||
      event.metaKey ||
      event.isComposing ||
      event.keyCode === 229
    ) {
      return;
    }

    event.preventDefault();
    if (!event.repeat && !sendButton.disabled) {
      form.requestSubmit(sendButton);
    }
  });

  noteInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.isComposing && event.keyCode !== 229) {
      event.preventDefault();
      messageInput.focus();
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

    const turnNumber = ++latestTurn;
    suggestions.clear();

    const notePath = noteInput.value.trim() || null;
    const assessTask = assessInput.checked;
    assessInput.disabled = true;
    sendButton.disabled = true;
    setConnectionBusy(true);

    messageInput.readOnly = true;
    noteInput.readOnly = true;
    setChatBusy(true);
    updateAttachment();
    empty.hidden = true;
    prompt.textContent = message;
    turn.hidden = false;
    reply.textContent = "";
    answer.hidden = true;
    source.hidden = true;
    source.textContent = "";
    transcript.scrollTop = 0;
    status.textContent = assessTask
      ? "Preparing an assessment from your notes…"
      : notePath
        ? "Preparing a reply with the Obsidian note…"
        : "Waiting for LM Studio…";

    let acceptingChunks = true;
    let replyStatus = "";
    let preferenceReview: PreferenceReviewed | undefined;
    let learningStatus = "";

    const showPreferenceReview = (): void => {
      if (!replyStatus || !preferenceReview || turnNumber !== latestTurn)
        return;

      const { suggestion, usage, unavailable } = preferenceReview;
      suggestions.offer(suggestion);

      if (unavailable) {
        status.textContent = `${replyStatus} Preference check unavailable.`;
      } else if (usage) {
        status.textContent = `${replyStatus} Preference check used ${usage.prompt_tokens} input and ${usage.completion_tokens} output tokens.`;
      } else {
        status.textContent = replyStatus;
      }
    };

    try {
      const onEvent = new Channel<ChatEvent>((event) => {
        if (event.kind === "learning_finished") {
          onLearningFinished(event.path);
          if (turnNumber === latestTurn) {
            learningStatus = event.status;
            if (replyStatus)
              status.textContent = `${replyStatus} ${learningStatus}`;
          }
          return;
        }

        if (turnNumber !== latestTurn) return;

        if (event.kind === "preference_reviewed") {
          preferenceReview = event;
          showPreferenceReview();
          return;
        }

        if (!acceptingChunks) {
          return;
        }

        if (event.kind === "started") {
          activeRequestId = event.id;
          stopButton.disabled = false;
          return;
        }

        reply.append(event.text);
        if (answer.hidden) {
          answer.hidden = false;
          if (!stopping) {
            status.textContent = "EVR is replying…";
          }
        }
      });

      const completedReply = await invoke<ChatReply | null>("send_chat", {
        message,
        notePath,
        assessTask,
        onEvent,
      });

      if (completedReply === null) {
        status.textContent = answer.hidden
          ? "Stopped."
          : "Stopped. Partial reply shown.";
        return;
      }

      reply.textContent = completedReply.content;
      const note = completedReply.source;
      if (note) {
        source.textContent = `Obsidian note included · ${note.path}${note.truncated ? " (excerpt shortened)" : ""}`;
      } else if (completedReply.previous_reply) {
        source.textContent = completedReply.previous_reply.truncated
          ? "Previous EVR reply excerpt included"
          : "Previous EVR reply included";
      } else {
        const paths = completedReply.memory_sources.map((memory) =>
          memory.via_graphify ? `${memory.path} (via Graphify)` : memory.path,
        );
        source.textContent =
          paths.length > 0
            ? `Saved memories included · ${paths.join(" · ")}`
            : "";
      }
      source.hidden = !source.textContent;
      answer.hidden = false;
      messageInput.value = "";
      noteInput.value = "";
      assessInput.checked = false;
      attachment.open = false;
      updateAttachment();
      const usage = completedReply.usage;
      replyStatus = usage
        ? `Reply received. ${usage.prompt_tokens} input and ${usage.completion_tokens} output tokens.`
        : "Reply received. Token counts unavailable.";
      status.textContent = replyStatus;

      suggestions.offer(completedReply.memory_suggestion);

      if (completedReply.learning_pending) {
        status.textContent = `${replyStatus} ${learningStatus || "EVR is deciding what to remember…"}`;
      }

      if (completedReply.preference_check_pending) {
        status.textContent = `${replyStatus} Checking for a lasting preference…`;
        showPreferenceReview();
      }
    } catch (error: unknown) {
      const message =
        typeof error === "string" ? error : "Could not get a reply. Try again.";
      status.textContent = answer.hidden
        ? message
        : `${message} Partial reply shown.`;
    } finally {
      acceptingChunks = false;
      activeRequestId = null;
      stopping = false;
      stopButton.disabled = true;
      sendButton.disabled = false;
      setConnectionBusy(false);

      messageInput.readOnly = false;
      noteInput.readOnly = false;
      assessInput.disabled = false;
      setChatBusy(false);
      updateAttachment();
      if (document.activeElement === document.body) {
        messageInput.focus();
      }
    }
  });
}
