use crate::graphify::GraphRelationship;
use std::collections::BTreeSet;

const MAX_MEMORIES: usize = 2;
const MAX_CONTEXT_BYTES: usize = 1_200;

#[derive(Clone, serde::Serialize)]
pub(crate) struct MemoryReference {
    #[serde(skip_serializing)]
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) fact: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) via_graphify: Option<GraphRelationship>,
}

pub(crate) struct MemoryQuery {
    terms: BTreeSet<String>,
    personal_lookup: bool,
}

impl MemoryQuery {
    pub(crate) fn from_message(message: &str) -> Option<Self> {
        let terms = keywords(message);
        let lower = message.trim().to_lowercase();
        let personal_lookup = lower.starts_with("what is my ")
            || lower.starts_with("what's my ")
            || lower.starts_with("what’s my ")
            || ((lower.starts_with("which ") || lower.starts_with("what "))
                && (lower.contains(" do i use") || lower.contains(" do i prefer")));

        let has_direct_topic = terms.iter().any(|term| is_direct_topic(term));
        if terms.len() < 2 && !(personal_lookup && has_direct_topic) {
            return None;
        }

        Some(Self {
            terms,
            personal_lookup,
        })
    }

    pub(crate) fn select(
        &self,
        candidates: impl IntoIterator<Item = MemoryReference>,
    ) -> Vec<MemoryReference> {
        let mut ranked: Vec<_> = candidates
            .into_iter()
            .filter_map(|note| self.score(&note).map(|score| (score, note)))
            .collect();

        ranked.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.name.cmp(&right.1.name))
        });

        fit_context(ranked.into_iter().map(|(_, note)| note))
    }

    fn score(&self, note: &MemoryReference) -> Option<usize> {
        let name = keywords(&note.name);
        let fact = keywords(&note.fact);
        let name_matches = self.terms.intersection(&name).count();
        let fact_matches = self.terms.intersection(&fact).count();
        let shared = self
            .terms
            .iter()
            .filter(|term| name.contains(*term) || fact.contains(*term))
            .count();

        let direct_match = self.personal_lookup
            && self
                .terms
                .iter()
                .any(|term| is_direct_topic(term) && fact.contains(term));

        (shared >= 2 || direct_match).then_some(3 * name_matches + fact_matches)
    }
}

pub(crate) fn fit_context(
    candidates: impl IntoIterator<Item = MemoryReference>,
) -> Vec<MemoryReference> {
    let mut selected = Vec::new();
    let mut used_bytes = 2; // The JSON array brackets.
    for note in candidates {
        let Ok(encoded) = serde_json::to_vec(&note) else {
            continue;
        };
        let bytes = encoded.len() + usize::from(!selected.is_empty());
        if used_bytes + bytes > MAX_CONTEXT_BYTES {
            continue;
        }

        used_bytes += bytes;
        selected.push(note);
        if selected.len() == MAX_MEMORIES {
            break;
        }
    }
    selected
}

fn is_direct_topic(term: &str) -> bool {
    matches!(term, "editor" | "reply")
}

fn keywords(text: &str) -> BTreeSet<String> {
    const COMMON_WORDS: &[&str] = &[
        "about", "again", "and", "ang", "ano", "are", "but", "called", "can", "chat", "could",
        "did", "does", "evr", "for", "from", "get", "had", "has", "have", "hello", "help", "how",
        "just", "like", "main", "mga", "name", "need", "our", "please", "remember", "say",
        "should", "show", "some", "tell", "than", "that", "the", "their", "them", "then", "there",
        "these", "they", "this", "those", "use", "used", "uses", "using", "usually", "want", "was",
        "were", "what", "when", "where", "which", "while", "who", "why", "will", "with", "would",
        "you", "your",
    ];

    text.split(|character: char| !character.is_alphanumeric())
        .filter_map(|raw| {
            let word = raw.to_lowercase();
            if word.chars().count() < 3 || COMMON_WORDS.contains(&word.as_str()) {
                return None;
            }

            let term = match word.as_str() {
                "ide" | "ides" | "editors" => "editor",
                "prefer" | "preferred" | "prefers" | "preferences" => "preference",
                "answer" | "answers" | "replies" | "respond" | "response" | "responses" => "reply",
                "projects" => "project",
                "routines" => "routine",
                "tools" => "tool",
                _ => word.as_str(),
            };

            Some(term.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(name: &str, fact: &str) -> MemoryReference {
        MemoryReference {
            name: name.to_owned(),
            path: format!("EVR Memory/evr-{name}.md"),
            fact: fact.to_owned(),
            via_graphify: None,
        }
    }

    #[test]
    fn ranks_name_matches_first_and_breaks_ties_by_name() {
        let query = MemoryQuery::from_message("What is my Rust project?").unwrap();
        let selected = query.select([
            memory("zebra", "The Rust project uses Copper Finch."),
            memory("alpha", "The Rust project runs locally."),
            memory("rust-project", "The Rust project uses SQLite."),
            memory("editor", "My editor is VS Code."),
        ]);

        let names: Vec<_> = selected.iter().map(|note| note.name.as_str()).collect();
        assert_eq!(names, ["rust-project", "alpha"]);
    }

    #[test]
    fn ignores_weak_matches_and_substrings() {
        assert!(MemoryQuery::from_message("Hello, EVR!").is_none());

        let query = MemoryQuery::from_message("How does Rust handle trust boundaries?").unwrap();
        let selected = query.select([memory("rust-tools", "I use Rust for EVR.")]);

        assert!(selected.is_empty());
    }

    #[test]
    fn recognizes_a_direct_personal_editor_question() {
        let query = MemoryQuery::from_message("Which IDE do I use?").unwrap();
        let selected = query.select([memory("vscode", "My main editor is VS Code.")]);

        assert_eq!(selected[0].path, "EVR Memory/evr-vscode.md");
    }

    #[test]
    fn measures_the_context_budget_after_json_escaping() {
        let query = MemoryQuery::from_message("What is my Rust project?").unwrap();
        let large_fact = format!("Rust project {}", "\\".repeat(610));
        let selected = query.select([
            memory("rust-project", &large_fact),
            memory("project-fact", "The Rust project is called Copper Finch."),
        ]);

        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "project-fact");
        assert!(serde_json::to_vec(&selected).unwrap().len() <= MAX_CONTEXT_BYTES);
    }
}
