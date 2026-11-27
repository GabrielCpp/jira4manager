use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftFailure {
    pub field: String,
    pub line: String,
    pub at: u64,
}

#[derive(Debug, Default)]
pub struct LeftSaves {
    left: HashSet<String>,
    unseen: HashMap<String, Vec<LeftFailure>>,
}

impl LeftSaves {
    pub fn leave(&mut self, key: &str, saving: bool) {
        if saving {
            self.left.insert(key.to_owned());
        }
    }

    #[must_use]
    pub fn was_left(&self, key: &str) -> bool {
        self.left.contains(key)
    }

    pub fn keep(&mut self, key: &str, failure: LeftFailure) {
        self.unseen.entry(key.to_owned()).or_default().push(failure);
    }

    pub fn settle(&mut self, key: &str, saving: bool) {
        if !saving {
            self.left.remove(key);
        }
    }

    #[must_use]
    pub fn take(&mut self, key: &str) -> Vec<LeftFailure> {
        self.unseen.remove(key).unwrap_or_default()
    }

    pub fn forget_before(&mut self, key: &str, started: u64) {
        if let Some(failures) = self.unseen.get_mut(key) {
            failures.retain(|failure| failure.at > started);
        }
    }

    pub fn restart(&mut self, key: &str, field: &str) {
        if let Some(failures) = self.unseen.get_mut(key) {
            failures.retain(|failure| failure.field != field);
        }
    }

    pub fn clear(&mut self) {
        self.left.clear();
        self.unseen.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(field: &str) -> LeftFailure {
        LeftFailure {
            field: field.to_owned(),
            line: format!("{field} not saved: HTTP 400"),
            at: 0,
        }
    }

    #[test]
    fn only_a_key_left_while_saving_counts_as_left() {
        let mut saves = LeftSaves::default();

        saves.leave("A-1", false);
        saves.leave("A-2", true);

        assert!(!saves.was_left("A-1"));
        assert!(saves.was_left("A-2"));
    }

    #[test]
    fn a_key_stays_left_until_its_last_save_ends() {
        let mut saves = LeftSaves::default();
        saves.leave("A-1", true);

        saves.settle("A-1", true);
        assert!(saves.was_left("A-1"));
        saves.settle("A-1", false);
        assert!(!saves.was_left("A-1"));
    }

    #[test]
    fn kept_failures_are_taken_once_in_the_order_they_came() {
        let mut saves = LeftSaves::default();
        saves.keep("A-1", failure("summary"));
        saves.keep("A-1", failure("priority"));

        assert_eq!(
            saves.take("A-1"),
            vec![failure("summary"), failure("priority")]
        );
        assert_eq!(saves.take("A-1"), Vec::new());
    }

    #[test]
    fn a_field_saved_again_drops_its_own_line_alone() {
        let mut saves = LeftSaves::default();
        saves.keep("A-1", failure("summary"));
        saves.keep("A-1", failure("priority"));

        saves.restart("A-1", "summary");

        assert_eq!(saves.take("A-1"), vec![failure("priority")]);
    }

    #[test]
    fn clearing_forgets_every_left_save() {
        let mut saves = LeftSaves::default();
        saves.leave("A-1", true);
        saves.keep("A-1", failure("summary"));

        saves.clear();

        assert!(!saves.was_left("A-1"));
        assert_eq!(saves.take("A-1"), Vec::new());
    }
}
