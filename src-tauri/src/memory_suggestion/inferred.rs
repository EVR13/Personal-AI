use std::time::Duration;

use serde::Deserialize;

use crate::{chat_stream::TokenUsage, connection_settings::ConnectionSettings, lm_studio};

use super::{
    MAX_SUGGESTION_LENGTH, MemorySuggestion, TRANSIENT_PHRASES, allows_memory_suggestion,
    suggestion_key, suggestion_name,
};

const DIRECTIONS: &str = include_str!("../../context/06-preference-review/CONTEXT.md");
const MAX_MESSAGE_LENGTH: usize = 480;
const MAX_RESPONSE_BYTES: usize = 8 * 1024;

pub(crate) struct PreferenceReview {
    pub suggestion: Option<MemorySuggestion>,
    pub usage: Option<TokenUsage>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    evidence: String,
    wording: String,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| !character.is_alphanumeric())
}

pub(crate) fn eligible(message: &str) -> bool {
    if message.encode_utf16().count() > MAX_MESSAGE_LENGTH
        || !allows_memory_suggestion(message)
        || message
            .lines()
            .any(|line| line.trim_start().starts_with('>'))
        || message.chars().filter(char::is_ascii_digit).count() >= 7
    {
        return false;
    }

    let lower = message.to_lowercase();
    let padded = format!(" {lower}");
    if TRANSIENT_PHRASES
        .iter()
        .any(|phrase| padded.contains(phrase))
        || [
            "just this once",
            "for this reply",
            "for this answer",
            "for this one",
        ]
        .iter()
        .any(|phrase| lower.contains(phrase))
    {
        return false;
    }

    let personal = words(&lower).any(|word| matches!(word, "i" | "me" | "my"))
        || ["from now on", "by default", "going forward", "in future"]
            .iter()
            .any(|phrase| lower.contains(phrase));

    personal
        && words(&lower).any(|word| {
            matches!(
                word,
                "answer"
                    | "answers"
                    | "reply"
                    | "replies"
                    | "respond"
                    | "response"
                    | "responses"
                    | "explain"
                    | "explanation"
                    | "explanations"
                    | "summary"
                    | "summaries"
                    | "bullets"
                    | "format"
                    | "tone"
                    | "language"
            )
        })
}

fn safe_line(text: &str) -> bool {
    !text.is_empty()
        && text.encode_utf16().count() <= MAX_SUGGESTION_LENGTH
        && text.chars().any(char::is_alphanumeric)
        && !text.chars().any(char::is_control)
        && text.chars().filter(char::is_ascii_digit).count() < 7
        && allows_memory_suggestion(text)
}

fn parse_suggestion(
    content: &str,
    message: &str,
    approved: &str,
) -> Result<Option<MemorySuggestion>, &'static str> {
    let candidate: Candidate =
        serde_json::from_str(content).map_err(|_| "The model returned invalid preference JSON.")?;
    let evidence = candidate.evidence.trim();
    let wording = candidate.wording.trim();

    if evidence.is_empty() && wording.is_empty() {
        return Ok(None);
    }

    if !safe_line(evidence)
        || evidence.chars().count() < 12
        || !message.contains(evidence)
        || !safe_line(wording)
    {
        return Err("The model returned an invalid or unsupported preference.");
    }

    let key = suggestion_key(wording);
    if approved.lines().any(|line| suggestion_key(line) == key) {
        return Ok(None);
    }

    Ok(Some(MemorySuggestion {
        name: suggestion_name("preference", wording),
        fact: wording.to_owned(),
        can_apply_to_replies: true,
    }))
}

fn parse_response(
    body: &[u8],
    message: &str,
    approved: &str,
) -> Result<PreferenceReview, &'static str> {
    let response: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| "LM Studio returned an unreadable preference result.")?;
    let choice = &response["choices"][0];

    if choice["finish_reason"].as_str() != Some("stop") {
        return Err("The model did not finish the preference check.");
    }

    let content = choice["message"]["content"]
        .as_str()
        .ok_or("The model returned an empty preference result.")?;
    let suggestion = parse_suggestion(content, message, approved)?;
    let usage = serde_json::from_value(response["usage"].clone()).ok();

    Ok(PreferenceReview { suggestion, usage })
}

pub(crate) async fn review(
    settings: &ConnectionSettings,
    message: &str,
    approved: &str,
) -> Result<PreferenceReview, &'static str> {
    let mut response = lm_studio::request(
        reqwest::Method::POST,
        settings.port,
        "/v1/chat/completions",
        Duration::from_secs(12),
    )
    .map_err(|_| "Could not prepare the local preference check.")?
    .json(&serde_json::json!({
        "model": &settings.model,
        "messages": [
            { "role": "system", "content": DIRECTIONS.trim() },
            { "role": "user", "content": serde_json::json!({ "message": message }).to_string() }
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": {
                "name": "evr_preference_review",
                "schema": {
                    "type": "object",
                    "properties": {
                        "evidence": { "type": "string" },
                        "wording": { "type": "string" }
                    },
                    "required": ["evidence", "wording"],
                    "additionalProperties": false
                }
            }
        },
        "stream": false,
        "temperature": 0,
        "max_tokens": 96
    }))
    .send()
    .await
    .map_err(|_| "The local preference check did not complete.")?;

    if !response.status().is_success() {
        return Err("LM Studio rejected the preference check.");
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "The preference response was interrupted.")?
    {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err("The preference response was too large.");
        }
        body.extend_from_slice(&chunk);
    }

    parse_response(&body, message, approved)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MESSAGE: &str = "Long replies are hard for me to follow.";
    const VALID: &str = r#"{"evidence":"Long replies are hard for me to follow.","wording":"Prefer concise replies."}"#;

    #[test]
    fn checks_likely_style_preferences_and_skips_private_quoted_or_temporary_messages() {
        assert!(eligible(MESSAGE));
        assert!(eligible("From now on, start explanations with an example."));

        for message in [
            "Why does Rust check lifetimes?",
            "Today, short replies work better for me.",
            "Long replies are hard for me to follow. Do not save this.",
            "> Long replies are hard for me to follow.",
            "My replies should include my private key.",
        ] {
            assert!(!eligible(message), "{message}");
        }
    }

    #[test]
    fn requires_exact_evidence_and_ignores_already_approved_wording() {
        let result = parse_suggestion(VALID, MESSAGE, "").unwrap().unwrap();
        assert!(result.can_apply_to_replies);
        assert_eq!(result.fact, "Prefer concise replies.");
        assert!(
            parse_suggestion(VALID, MESSAGE, "prefer concise replies!")
                .unwrap()
                .is_none()
        );

        assert!(parse_suggestion(VALID, "I like Rust.", "").is_err());
        assert!(
            parse_suggestion(r#"{"evidence":"","wording":""}"#, MESSAGE, "")
                .unwrap()
                .is_none()
        );
        assert!(parse_suggestion("I found a preference.", MESSAGE, "").is_err());
    }

    #[test]
    fn rejects_an_unfinished_result_and_reads_separate_token_usage() {
        let mut body = serde_json::json!({
            "choices": [{ "finish_reason": "length", "message": { "content": VALID } }],
            "usage": { "prompt_tokens": 99, "completion_tokens": 32 }
        });
        assert!(parse_response(body.to_string().as_bytes(), MESSAGE, "").is_err());

        body["choices"][0]["finish_reason"] = serde_json::json!("stop");
        let result = parse_response(body.to_string().as_bytes(), MESSAGE, "").unwrap();
        assert!(result.suggestion.is_some());
        assert!(result.usage.is_some());
    }
}
