use std::collections::{BTreeMap, BTreeSet};

use super::{MemorySuggestion, reviewable_message, suggestion_key, suggestion_name};

const RECENT_TURNS: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ReplyCorrection {
    Concise,
    Detailed,
    PlainLanguage,
    Bullets,
    Paragraphs,
}

impl ReplyCorrection {
    fn wording(self) -> &'static str {
        match self {
            Self::Concise => "Prefer concise replies.",
            Self::Detailed => "Prefer more detailed replies.",
            Self::PlainLanguage => "Prefer plain language and explain necessary jargon.",
            Self::Bullets => "Use bullet points for lists.",
            Self::Paragraphs => "Prefer short paragraphs over bullet points.",
        }
    }

    fn opposite(self) -> Option<Self> {
        match self {
            Self::Concise => Some(Self::Detailed),
            Self::Detailed => Some(Self::Concise),
            Self::Bullets => Some(Self::Paragraphs),
            Self::Paragraphs => Some(Self::Bullets),
            Self::PlainLanguage => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CorrectionMatch {
    Clear(ReplyCorrection),
    Ambiguous,
}

pub(crate) fn detect(message: &str) -> Option<CorrectionMatch> {
    let lower = reviewable_message(message)?;
    let mut sentences = lower.split(['.', '!', '?', '\n']);
    let first = classify(sentences.next()?)?;

    if sentences.filter_map(classify).any(|other| other != first) {
        return Some(CorrectionMatch::Ambiguous);
    }

    Some(CorrectionMatch::Clear(first))
}

pub(crate) fn is_reply_revision(message: &str) -> bool {
    let lower = message
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_lowercase();
    let normalized = normalize_words(&lower);
    let request = match normalized.split_once(". ") {
        Some((
            request,
            "do not save this"
            | "do not learn from this"
            | "don't save this"
            | "don't learn from this",
        )) => request,
        _ => &normalized,
    };
    let request = [
        "just this once, ",
        "for this reply, ",
        "for this answer, ",
        "for this one, ",
    ]
    .iter()
    .find_map(|prefix| request.strip_prefix(*prefix))
    .unwrap_or(request);

    classify_revision(without_politeness(request)).is_some()
}

fn normalize_words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_politeness(text: &str) -> &str {
    let request = ["please ", "please, ", "could you ", "can you "]
        .iter()
        .find_map(|prefix| text.strip_prefix(*prefix))
        .unwrap_or(text);
    request.strip_suffix(", please").unwrap_or(request)
}

fn classify(sentence: &str) -> Option<ReplyCorrection> {
    let normalized = normalize_words(sentence);
    let request = without_politeness(&normalized);
    let feedback = request.strip_suffix(" for me").unwrap_or(request);
    let description = [
        "that was ",
        "that reply was ",
        "that answer was ",
        "that explanation was ",
        "your reply was ",
        "your answer was ",
        "your explanation was ",
        "your last reply was ",
        "your last answer was ",
        "the previous reply was ",
        "the previous answer was ",
    ]
    .iter()
    .find_map(|prefix| feedback.strip_prefix(*prefix));

    use ReplyCorrection::*;

    match description {
        Some("too long" | "too wordy" | "too detailed") => return Some(Concise),
        Some("too short" | "too brief") => return Some(Detailed),
        Some("too technical") => return Some(PlainLanguage),
        _ => {}
    }

    classify_revision(request)
}

fn classify_revision(request: &str) -> Option<ReplyCorrection> {
    use ReplyCorrection::*;

    match request {
        "make that shorter"
        | "make it shorter"
        | "shorten that reply"
        | "shorten your reply"
        | "make that more concise" => Some(Concise),
        "add more detail to that answer" | "make that more detailed" | "expand on that answer" => {
            Some(Detailed)
        }
        "explain that more simply"
        | "explain it more simply"
        | "put that in plain english"
        | "use simpler language in that reply" => Some(PlainLanguage),
        "put that in bullet points"
        | "use bullets for that reply"
        | "use bullet points for that answer" => Some(Bullets),
        "rewrite that in paragraphs"
        | "put that in paragraphs"
        | "use paragraphs for that reply" => Some(Paragraphs),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct CorrectionHistory {
    last_ordinary_id: Option<u32>,
    completed_turns: u64,
    last_seen: BTreeMap<ReplyCorrection, u64>,
    offered: BTreeSet<ReplyCorrection>,
}

impl CorrectionHistory {
    pub(crate) fn record(
        &mut self,
        reply_id: u32,
        correction: Option<ReplyCorrection>,
        approved: &str,
    ) -> Option<MemorySuggestion> {
        if self.last_ordinary_id == Some(reply_id) {
            return None;
        }

        let follows_completed_reply = self.last_ordinary_id == Some(reply_id.wrapping_sub(1));
        self.last_ordinary_id = Some(reply_id);
        self.completed_turns += 1;

        let correction = correction.filter(|_| follows_completed_reply)?;
        if let Some(opposite) = correction.opposite() {
            self.last_seen.remove(&opposite);
        }

        let previous = self.last_seen.insert(correction, self.completed_turns)?;
        if self.completed_turns - previous >= RECENT_TURNS {
            return None;
        }

        let wording = correction.wording();
        let key = suggestion_key(wording);
        if approved.lines().any(|line| suggestion_key(line) == key)
            || !self.offered.insert(correction)
        {
            return None;
        }

        Some(MemorySuggestion {
            name: suggestion_name("correction", wording),
            fact: wording.to_owned(),
            can_apply_to_replies: true,
            repeated_correction: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revises_clear_standalone_requests_even_when_learning_is_skipped() {
        assert!(is_reply_revision("Make that shorter."));
        assert!(is_reply_revision("Could you put that in bullet points?"));

        for message in [
            "Just this once, make it shorter.",
            "Make that shorter. Do not learn from this.",
        ] {
            assert!(is_reply_revision(message), "{message}");
            assert_eq!(detect(message), None);
        }

        assert!(!is_reply_revision("That reply was too long."));
        assert!(!is_reply_revision("Explain branches in two sentences."));
        assert!(!is_reply_revision("Make that shorter. Explain branches."));
    }

    #[test]
    fn groups_clear_corrections_and_leaves_ordinary_requests_alone() {
        use ReplyCorrection::*;

        for (message, kind) in [
            ("That reply was too long.", Concise),
            ("Your answer was too wordy for me.", Concise),
            ("Can you make that shorter?", Concise),
            ("That was too technical.", PlainLanguage),
            ("Put that in bullet points.", Bullets),
            ("Please rewrite that in paragraphs.", Paragraphs),
        ] {
            assert_eq!(detect(message), Some(CorrectionMatch::Clear(kind)));
        }

        assert_eq!(detect("Please explain Git in three bullets."), None);
        assert_eq!(detect("Long replies are hard for me to follow."), None);
    }

    #[test]
    fn skips_private_temporary_and_quoted_messages_and_flags_conflicts() {
        for message in [
            "That reply was too long. Do not learn from this.",
            "That reply was too long. I am sharing my API key.",
            "> That reply was too long.",
            "That reply was too long. Just this once, make it shorter.",
            "\"Your answer was too wordy.\"",
        ] {
            assert_eq!(detect(message), None, "{message}");
        }

        assert_eq!(
            detect("That reply was too long. Your answer was too short."),
            Some(CorrectionMatch::Ambiguous)
        );
    }

    #[test]
    fn needs_two_distinct_corrections_and_only_offers_once_per_launch() {
        let mut history = CorrectionHistory::default();
        let correction = Some(ReplyCorrection::Concise);

        assert!(history.record(1, correction, "").is_none());
        assert!(history.record(2, correction, "").is_none());
        assert!(history.record(2, correction, "").is_none());

        let suggestion = history.record(3, correction, "").unwrap();
        assert_eq!(suggestion.fact, "Prefer concise replies.");
        assert!(suggestion.repeated_correction);
        assert!(history.record(4, correction, "").is_none());
    }

    #[test]
    fn a_correction_needs_a_completed_ordinary_predecessor() {
        let mut history = CorrectionHistory::default();
        let correction = Some(ReplyCorrection::Concise);

        assert!(history.record(1, None, "").is_none());
        assert!(history.record(3, correction, "").is_none());
        assert!(history.record(4, correction, "").is_none());
        assert!(history.record(5, correction, "").is_some());
    }

    #[test]
    fn opposite_corrections_clear_evidence_and_old_evidence_expires() {
        let mut history = CorrectionHistory::default();
        let short = Some(ReplyCorrection::Concise);
        let detailed = Some(ReplyCorrection::Detailed);

        let _ = history.record(1, None, "");
        let _ = history.record(2, short, "");
        let _ = history.record(3, detailed, "");
        assert!(history.record(4, short, "").is_none());

        for id in 5..=11 {
            let _ = history.record(id, None, "");
        }

        assert!(history.record(12, short, "").is_none());
        assert!(history.record(13, short, "").is_some());
    }

    #[test]
    fn skips_wording_that_is_already_approved() {
        let mut history = CorrectionHistory::default();
        let correction = Some(ReplyCorrection::Concise);

        let _ = history.record(1, None, "");
        let _ = history.record(2, correction, "");
        assert!(
            history
                .record(3, correction, "Use examples.\nprefer concise replies!")
                .is_none()
        );
    }
}
