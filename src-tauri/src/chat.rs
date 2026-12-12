use crate::chat_control::ActiveChat;
use crate::chat_prompt::{
    PreviousReply, PreviousReplyMode, ReplyContext, render_assessment_prompt, render_prompt,
};
use crate::chat_stream::{ChatReply, TokenUsage};
use crate::connection_settings::ConnectionSettings;
use crate::lm_studio;
use crate::memory::{chat_learning, recall_memories};
use crate::memory_suggestion::{
    MemorySuggestion,
    corrections::{self, CorrectionMatch},
    inferred, suggest_memory,
};
use crate::response_preferences::load_chat_settings;
use crate::vault_note::{VaultSource, load_note_excerpt};
use std::time::Duration;

const MAX_MESSAGE_LENGTH: usize = 2_000;

fn previous_reply_mode(
    message: &str,
    note_path: Option<&str>,
    assess_task: bool,
) -> Option<PreviousReplyMode> {
    if note_path.is_some() || assess_task {
        return None;
    }
    if corrections::is_reply_revision(message) {
        return Some(PreviousReplyMode::Revise);
    }

    let lower = message
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_lowercase();
    let normalized = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let request = normalized
        .strip_prefix("please, ")
        .or_else(|| normalized.strip_prefix("please "))
        .unwrap_or(&normalized);
    let request = ["can you ", "could you ", "would you "]
        .iter()
        .find_map(|prefix| request.strip_prefix(*prefix))
        .unwrap_or(request);
    let request = request.strip_suffix(", please").unwrap_or(request);

    match request {
        "why"
        | "why is that"
        | "why does that happen"
        | "why do you say that"
        | "explain why"
        | "how so"
        | "what do you mean"
        | "what do you mean by that"
        | "explain that"
        | "clarify that"
        | "elaborate on that"
        | "give an example"
        | "give me an example"
        | "give an example of that"
        | "give me an example of that"
        | "show an example"
        | "show me an example"
        | "show me an example of that" => Some(PreviousReplyMode::FollowUp),
        _ if is_targeted_follow_up(request) => Some(PreviousReplyMode::FollowUp),
        _ => None,
    }
}

fn is_targeted_follow_up(request: &str) -> bool {
    let explicit_question = [
        "in your last reply, ",
        "in your previous reply, ",
        "in your last answer, ",
        "in your previous answer, ",
    ]
    .iter()
    .find_map(|prefix| request.strip_prefix(*prefix));

    if explicit_question.is_some_and(|question| {
        matches!(
            question.split_whitespace().next(),
            Some(
                "why"
                    | "what"
                    | "how"
                    | "which"
                    | "can"
                    | "could"
                    | "would"
                    | "explain"
                    | "clarify"
                    | "expand"
                    | "compare"
                    | "give"
                    | "show"
            )
        )
    }) {
        return true;
    }

    let Some(reference) = [
        "why did you recommend ",
        "why did you suggest ",
        "what do you mean by ",
        "explain ",
        "clarify ",
        "expand on ",
        "give an example of ",
        "show me an example of ",
    ]
    .iter()
    .find_map(|prefix| request.strip_prefix(*prefix)) else {
        return false;
    };

    let mut words = reference
        .strip_prefix("the ")
        .unwrap_or(reference)
        .split_whitespace();
    let (Some(first), Some(second), None) = (words.next(), words.next(), words.next()) else {
        return false;
    };

    let is_part = |word: &str| {
        matches!(
            word,
            "option" | "step" | "point" | "item" | "paragraph" | "example"
        )
    };

    (matches!(
        first,
        "first" | "second" | "third" | "fourth" | "fifth" | "last"
    ) && is_part(second))
        || (is_part(first) && second.parse::<u16>().is_ok_and(|number| number > 0))
}

#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatEvent {
    Started {
        id: u32,
    },
    Text {
        text: String,
    },
    LearningFinished {
        path: Option<String>,
        status: &'static str,
    },
    PreferenceReviewed {
        suggestion: Option<MemorySuggestion>,
        usage: Option<TokenUsage>,
        unavailable: bool,
    },
}

#[derive(serde::Serialize)]
struct IncludedMemory {
    path: String,
    via_graphify: bool,
}

#[derive(serde::Serialize)]
struct PreviousReplySource {
    truncated: bool,
}

#[derive(serde::Serialize)]
pub struct ChatCompletion {
    #[serde(flatten)]
    reply: ChatReply,
    source: Option<VaultSource>,
    previous_reply: Option<PreviousReplySource>,
    memory_sources: Vec<IncludedMemory>,
    memory_suggestion: Option<MemorySuggestion>,
    preference_check_pending: bool,
    learning_pending: bool,
}

#[tauri::command]
pub async fn send_chat(
    app: tauri::AppHandle,
    message: String,
    note_path: Option<String>,
    assess_task: Option<bool>,
    on_event: tauri::ipc::Channel<ChatEvent>,
    active_chat: tauri::State<'_, ActiveChat>,
) -> Result<Option<ChatCompletion>, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Enter a message first.".to_owned());
    }
    if message.encode_utf16().count() > MAX_MESSAGE_LENGTH {
        return Err("Keep your message under 2,000 characters.".to_owned());
    }

    let assess_task = assess_task.unwrap_or_default();
    let may_review = !assess_task && note_path.is_none();
    let previous_mode = previous_reply_mode(message, note_path.as_deref(), assess_task);
    let (running, cancelled) = active_chat.begin()?;
    let previous_reply = running
        .prepare_previous_reply(previous_mode.is_some())?
        .zip(previous_mode);

    on_event
        .send(ChatEvent::Started { id: running.id })
        .map_err(|_| "EVR could not start displaying the reply.".to_owned())?;
    let learning = if may_review {
        chat_learning::capture(app.clone()).await
    } else {
        Ok(None)
    };
    let use_legacy_suggestions = matches!(&learning, Ok(None));

    let (mut completed, settings, wording) = tokio::select! {
        biased;
        result = cancelled => {
            return result
                .map(|()| None)
                .map_err(|_| "EVR lost track of the active reply.".to_owned());
        }
        result = stream_chat(
            app.clone(), message, note_path, assess_task, previous_reply,
            use_legacy_suggestions, &on_event
        ) => result?,
    };

    running.remember_completed_reply(completed.reply.content());

    if !use_legacy_suggestions {
        if let Ok(Some(target)) = learning
            && previous_mode.is_none()
            && chat_learning::eligible(message)
            && let Some(cancelled) = running.begin_preference_review()
        {
            completed.learning_pending = true;
            let message = message.to_owned();

            tauri::async_runtime::spawn(async move {
                let decision = tokio::select! {
                    biased;
                    _ = cancelled => return,
                    decision = chat_learning::decide(&settings, &message) => decision,
                };

                let (path, status) =
                    match chat_learning::record(app, target, settings.model, message, decision)
                        .await
                    {
                        Ok(result) => (result.path, result.status),
                        Err(_) => (None, "EVR could not finish recording the learning outcome."),
                    };
                let _ = on_event.send(ChatEvent::LearningFinished { path, status });
            });
        }
        return Ok(Some(completed));
    }

    let correction = if may_review && completed.memory_suggestion.is_none() {
        corrections::detect(message)
    } else {
        None
    };

    if may_review {
        let style = match correction {
            Some(CorrectionMatch::Clear(style)) => Some(style),
            _ => None,
        };

        if let Some(suggestion) = running.record_ordinary_reply(style, &wording) {
            completed.memory_suggestion = Some(suggestion);
        }
    }

    if may_review
        && previous_mode.is_none()
        && correction.is_none()
        && completed.memory_suggestion.is_none()
        && inferred::eligible(message)
        && let Some(review_cancelled) = running.begin_preference_review()
    {
        completed.preference_check_pending = true;
        let message = message.to_owned();

        tauri::async_runtime::spawn(async move {
            let review = tokio::select! {
                biased;
                _ = review_cancelled => return,
                review = inferred::review(&settings, &message, &wording) => review,
            };

            let (suggestion, usage, unavailable) = match review {
                Ok(review) => (review.suggestion, review.usage, false),
                Err(error) => {
                    eprintln!("EVR preference check. {error}");
                    (None, None, true)
                }
            };

            let _ = on_event.send(ChatEvent::PreferenceReviewed {
                suggestion,
                usage,
                unavailable,
            });
        });
    }

    Ok(Some(completed))
}

#[tauri::command]
pub fn stop_chat(
    request_id: u32,
    active_chat: tauri::State<'_, ActiveChat>,
) -> Result<bool, String> {
    active_chat.stop(request_id)
}

async fn stream_chat(
    app: tauri::AppHandle,
    message: &str,
    note_path: Option<String>,
    assess_task: bool,
    previous_reply: Option<(PreviousReply, PreviousReplyMode)>,
    use_legacy_suggestions: bool,
    on_event: &tauri::ipc::Channel<ChatEvent>,
) -> Result<(ChatCompletion, ConnectionSettings, String), String> {
    let (excerpt, memories) = if let Some(path) = note_path {
        (
            Some(load_note_excerpt(app.clone(), path).await?),
            Vec::new(),
        )
    } else if previous_reply.is_some() {
        (None, Vec::new())
    } else {
        let recalled = recall_memories(app.clone(), message).await;
        let memories = if assess_task {
            recalled?
        } else {
            recalled.unwrap_or_default()
        };
        (None, memories)
    };

    let (settings, wording) = load_chat_settings(app).await?;
    let context = match (excerpt.as_ref(), previous_reply.as_ref()) {
        (Some(note), _) => ReplyContext::Attached(note),
        (None, Some((previous, mode))) => ReplyContext::PreviousReply(previous, *mode),
        (None, None) if !memories.is_empty() => ReplyContext::Recalled(&memories),
        (None, None) => ReplyContext::Plain,
    };
    let content = if assess_task {
        render_assessment_prompt(message, &wording, context)?
    } else {
        render_prompt(message, &wording, context)
    };
    let source = excerpt.map(|note| note.source);
    let memory_sources = memories
        .into_iter()
        .map(|note| IncludedMemory {
            path: note.path,
            via_graphify: note.via_graphify.is_some(),
        })
        .collect();
    let port = settings.port;
    let model = &settings.model;
    let request = lm_studio::request(
        reqwest::Method::POST,
        port,
        "/v1/chat/completions",
        Duration::from_secs(120),
    )?
    .json(&serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": content }],
        "stream": true,
        "stream_options": { "include_usage": true },
        "max_tokens": 2048
    }));

    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            "LM Studio took too long to reply. Try a shorter message.".to_owned()
        } else if error.is_connect() {
            format!("Could not connect to LM Studio on port {port}. Check the server and retry.")
        } else {
            "Could not send the message to LM Studio.".to_owned()
        }
    })?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(lm_studio::TOKEN_ERROR.to_owned());
    }
    if !status.is_success() {
        return Err(format!(
            "LM Studio returned HTTP {status}. Check that {model} is loaded."
        ));
    }

    let reply = crate::chat_stream::read_reply(response, |text| {
        on_event
            .send(ChatEvent::Text {
                text: text.to_owned(),
            })
            .map_err(|_| "EVR could not display the next part of the reply.".to_owned())
    })
    .await?;

    let memory_suggestion =
        if use_legacy_suggestions && !assess_task && source.is_none() && previous_reply.is_none() {
            suggest_memory(message)
        } else {
            None
        };

    Ok((
        ChatCompletion {
            reply,
            source,
            previous_reply: previous_reply
                .as_ref()
                .map(|(previous, _)| PreviousReplySource {
                    truncated: previous.truncated,
                }),
            memory_sources,
            memory_suggestion,
            preference_check_pending: false,
            learning_pending: false,
        },
        settings,
        wording,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_follow_ups_and_rewrites_select_their_own_modes() {
        for message in [
            "Why?",
            "  Why is that?!  ",
            "Can you give an example?",
            "Please, could you show me an example of that?",
        ] {
            assert_eq!(
                previous_reply_mode(message, None, false),
                Some(PreviousReplyMode::FollowUp),
                "{message}"
            );
        }

        assert_eq!(
            previous_reply_mode("Make that shorter.", None, false),
            Some(PreviousReplyMode::Revise)
        );
        for message in [
            "Why do Git branches exist?",
            "Can you give an example of a Rust enum?",
            "Why? Explain ownership first.",
            "That reply was too long.",
        ] {
            assert_eq!(previous_reply_mode(message, None, false), None, "{message}");
        }
    }

    #[test]
    fn targeted_follow_ups_use_a_reference_to_the_previous_reply() {
        for message in [
            "Why did you recommend the second option?",
            "What do you mean by step 2?",
            "Can you explain the last point?",
            "In your last reply, what does quorum mean?",
        ] {
            assert_eq!(
                previous_reply_mode(message, None, false),
                Some(PreviousReplyMode::FollowUp),
                "{message}"
            );
        }

        for message in [
            "Why did you recommend Rust?",
            "Can you explain the second step in setting up Rust?",
            "What do you mean by step 0?",
            "In your last reply,",
        ] {
            assert_eq!(previous_reply_mode(message, None, false), None, "{message}");
        }
    }

    #[test]
    fn explicit_attachments_and_assessments_take_priority() {
        for message in [
            "Why?",
            "Make that shorter.",
            "Why did you recommend the second option?",
        ] {
            assert_eq!(
                previous_reply_mode(message, Some("Projects/example.md"), false),
                None
            );
            assert_eq!(previous_reply_mode(message, None, true), None);
        }
    }
}
