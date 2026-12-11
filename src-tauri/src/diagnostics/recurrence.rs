#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Observation {
    Issue,
    Healthy,
}

#[derive(Clone, Copy, Default)]
enum Episode {
    #[default]
    Unseen,
    FirstIssue,
    Recovered,
    RecurringIssue,
}

#[derive(Default)]
pub(super) struct EpisodeTracker {
    scope: Option<[u8; 32]>,
    episode: Episode,
}

impl EpisodeTracker {
    pub(super) fn select(&mut self, scope: Option<[u8; 32]>) {
        if self.scope != scope {
            *self = Self {
                scope,
                ..Self::default()
            };
        }
    }

    pub(super) fn observe(&mut self, observation: Option<Observation>) -> bool {
        let Some(observation) = observation else {
            return false;
        };
        if self.scope.is_none() {
            return false;
        }

        use Episode::{FirstIssue, Recovered, RecurringIssue, Unseen};
        use Observation::{Healthy, Issue};

        self.episode = match (self.episode, observation) {
            (Unseen, Issue) => FirstIssue,
            (FirstIssue | RecurringIssue, Healthy) => Recovered,
            (Recovered, Issue) => RecurringIssue,
            (episode, _) => episode,
        };

        observation == Issue && matches!(self.episode, RecurringIssue)
    }
}

#[derive(Default)]
pub(super) struct History {
    pub(super) model: EpisodeTracker,
    pub(super) graphify: EpisodeTracker,
}

#[derive(serde::Serialize)]
pub(super) struct Improvement {
    title: &'static str,
    evidence: &'static str,
    proposal: &'static str,
}

pub(super) const MODEL_IMPROVEMENT: Improvement = Improvement {
    title: "Offer loaded models beside Retry",
    evidence: "Diagnostics found the same saved model absent twice, with a check confirming it was loaded in between.",
    proposal: "After a model-related send failure, offer Detect loaded models near Retry. Keep the draft, explain an empty list, and let the user approve any model change.",
};

pub(super) const GRAPHIFY_IMPROVEMENT: Improvement = Improvement {
    title: "Show which memories triggered a rebuild",
    evidence: "Diagnostics recommended rebuilding the same vault on two occasions, with a fresh export confirmed in between.",
    proposal: "Add a preview of the newer approved notes and inactive sources in the rebuild controls so the user can see what changed before preparing an export.",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recurrence_requires_confirmed_recovery_between_issues() {
        let mut tracker = EpisodeTracker::default();
        tracker.select(Some([1; 32]));

        assert!(!tracker.observe(Some(Observation::Issue)));
        assert!(!tracker.observe(Some(Observation::Issue)));
        assert!(!tracker.observe(None));
        assert!(!tracker.observe(Some(Observation::Issue)));
        assert!(!tracker.observe(Some(Observation::Healthy)));
        assert!(tracker.observe(Some(Observation::Issue)));
        assert!(!tracker.observe(Some(Observation::Healthy)));
    }

    #[test]
    fn selecting_a_different_scope_discards_previous_evidence() {
        let mut tracker = EpisodeTracker::default();
        tracker.select(Some([1; 32]));
        assert!(!tracker.observe(Some(Observation::Issue)));
        assert!(!tracker.observe(Some(Observation::Healthy)));

        tracker.select(Some([2; 32]));
        assert!(!tracker.observe(Some(Observation::Issue)));

        tracker.select(None);
        assert!(!tracker.observe(Some(Observation::Issue)));

        tracker.select(Some([1; 32]));
        assert!(!tracker.observe(Some(Observation::Issue)));
    }
}
