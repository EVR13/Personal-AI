use sha2::{Digest, Sha256};

pub(crate) mod corrections;
pub(crate) mod inferred;

const MAX_SUGGESTION_LENGTH: usize = 220;

const RULES: &[(&str, &str)] = &[
    ("i prefer ", "preference"),
    ("i'd prefer ", "preference"),
    ("i’d prefer ", "preference"),
    ("i usually use ", "tool"),
    ("i use ", "tool"),
    ("my main editor is ", "editor"),
    ("my default editor is ", "editor"),
    ("my project uses ", "project"),
    ("i usually ", "routine"),
];

const SKIP_MESSAGE_PHRASES: &[&str] = &[
    "don't remember",
    "don’t remember",
    "do not remember",
    "don't save",
    "don’t save",
    "do not save",
    "don't store",
    "don’t store",
    "do not store",
    "don't learn",
    "don’t learn",
    "do not learn",
    "off the record",
    "keep this private",
    "for example",
    "pretend ",
    "hypothetically",
    "password",
    "passcode",
    "api key",
    "api token",
    "access token",
    "private key",
    "recovery code",
    "verification code",
    "credit card",
    "bank account",
    "social security",
    "phone number",
    "home address",
    "diagnosed with",
];

const TRANSIENT_PHRASES: &[&str] = &[
    " today",
    " tonight",
    " tomorrow",
    " right now",
    " for now",
    " this time",
    " this week",
    " temporarily",
];

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct MemorySuggestion {
    pub name: String,
    pub fact: String,
    pub can_apply_to_replies: bool,
    pub repeated_correction: bool,
}

pub(crate) fn allows_memory_suggestion(message: &str) -> bool {
    let lower = message.to_lowercase();
    !message.contains(['`', '"', '“', '”', '@'])
        && !SKIP_MESSAGE_PHRASES
            .iter()
            .any(|phrase| lower.contains(phrase))
}

fn reviewable_message(message: &str) -> Option<String> {
    const MAX_REVIEW_MESSAGE_LENGTH: usize = 480;

    if message.encode_utf16().count() > MAX_REVIEW_MESSAGE_LENGTH
        || !allows_memory_suggestion(message)
        || message
            .lines()
            .any(|line| line.trim_start().starts_with('>'))
        || message.chars().filter(char::is_ascii_digit).count() >= 7
    {
        return None;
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
        return None;
    }

    Some(lower)
}
fn suggestion_key(text: &str) -> String {
    text.trim()
        .trim_end_matches(['.', '!'])
        .trim()
        .to_lowercase()
}

fn suggestion_name(kind: &str, wording: &str) -> String {
    let digest = Sha256::digest(suggestion_key(wording).as_bytes());
    let suffix: String = digest[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("chat-{kind}-{suffix}")
}

pub fn suggest_memory(message: &str) -> Option<MemorySuggestion> {
    if !allows_memory_suggestion(message) {
        return None;
    }

    message
        .lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .find_map(suggest_from_line)
}

fn suggest_from_line(line: &str) -> Option<MemorySuggestion> {
    let mut start = 0;
    for (offset, character) in line.char_indices() {
        let end = offset + character.len_utf8();
        let sentence_end = matches!(character, '.' | '!' | '?')
            && line[end..].chars().next().is_none_or(char::is_whitespace);

        if sentence_end {
            if let Some(suggestion) = suggest_from_sentence(&line[start..end]) {
                return Some(suggestion);
            }
            start = end;
        }
    }

    suggest_from_sentence(&line[start..])
}

fn suggest_from_sentence(sentence: &str) -> Option<MemorySuggestion> {
    let fact = sentence.trim();
    if fact.ends_with('?')
        || fact.encode_utf16().count() > MAX_SUGGESTION_LENGTH
        || fact.chars().any(char::is_control)
        || fact.chars().filter(char::is_ascii_digit).count() >= 7
    {
        return None;
    }

    let lower = fact.to_lowercase();
    if TRANSIENT_PHRASES
        .iter()
        .any(|phrase| lower.contains(phrase))
    {
        return None;
    }

    let (detail, kind) = RULES
        .iter()
        .find_map(|&(prefix, kind)| lower.strip_prefix(prefix).map(|detail| (detail, kind)))?;
    let detail = detail.trim_end_matches(['.', '!']).trim();
    let first_word = detail.split_whitespace().next()?;
    if !detail.chars().any(char::is_alphanumeric)
        || matches!(
            first_word,
            "it" | "this" | "that" | "these" | "those" | "them"
        )
    {
        return None;
    }

    let can_apply_to_replies = kind == "preference"
        && detail
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| {
                matches!(
                    word,
                    "reply"
                        | "replies"
                        | "respond"
                        | "response"
                        | "responses"
                        | "answer"
                        | "answers"
                        | "explain"
                        | "explanation"
                        | "explanations"
                        | "summaries"
                        | "tone"
                )
            });

    Some(MemorySuggestion {
        name: suggestion_name(kind, fact),
        fact: fact.to_owned(),
        can_apply_to_replies,
        repeated_correction: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_reply_preferences_for_response_style_and_keeps_tool_facts_separate() {
        let style = suggest_memory("I'd prefer replies in short bullet points.").unwrap();
        assert!(style.can_apply_to_replies);

        let tool = suggest_memory("I prefer VS Code.").unwrap();
        assert!(!tool.can_apply_to_replies);
    }

    #[test]
    fn suggests_one_exact_statement_from_regular_chat() {
        let suggestion = suggest_memory(
            "Hi EVR. I usually use Node.js for tooling. I prefer short replies. Can you help?",
        )
        .unwrap();

        assert_eq!(suggestion.fact, "I usually use Node.js for tooling.");
        assert!(suggestion.name.starts_with("chat-tool-"));
    }

    #[test]
    fn skips_questions_quotes_and_ambiguous_statements() {
        for input in [
            "Can you explain Rust lifetimes?",
            "I use VS Code?",
            "\"I prefer short replies.\"",
            "> I use VS Code. I prefer short replies.",
            "I prefer it.",
            "For example, I prefer short replies.",
        ] {
            assert!(suggest_memory(input).is_none(), "{input}");
        }
    }

    #[test]
    fn skips_temporary_private_and_opted_out_messages() {
        for input in [
            "I use VS Code today.",
            "I prefer concise replies. Do not save this.",
            "I use my API key for this.",
            "I usually contact evr@example.com.",
            "I prefer using account 1234567.",
        ] {
            assert!(suggest_memory(input).is_none(), "{input}");
        }
    }

    #[test]
    fn uses_the_same_default_name_for_case_and_punctuation_variants() {
        let first = suggest_memory("I prefer concise replies.").unwrap();
        let second = suggest_memory("i prefer concise replies!").unwrap();

        assert_eq!(first.name, second.name);
        assert_ne!(first.fact, second.fact);
    }
}
