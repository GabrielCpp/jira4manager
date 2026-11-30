use jira_api::IssueType;

use crate::snapshot::TypeChip;
use crate::state::filters::{Filters, type_chips};

#[derive(Debug, Clone, PartialEq, Eq)]
struct FilterOwner {
    project: String,
    board: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct BoardFilters {
    owner: Option<FilterOwner>,
    pub filters: Filters,
    chosen: Option<IssueType>,
}

impl BoardFilters {
    pub fn settle(&mut self, project: &str, board: Option<u64>) {
        let another = self.owner.as_ref().is_some_and(|owner| {
            owner.project != project
                || matches!((owner.board, board), (Some(held), Some(shown)) if held != shown)
        });
        if another {
            self.reset();
        }
        let kept = self
            .owner
            .as_ref()
            .filter(|_| !another)
            .and_then(|owner| owner.board);
        self.owner = Some(FilterOwner {
            project: project.to_owned(),
            board: board.or(kept),
        });
    }

    pub fn reset(&mut self) {
        self.filters.reset();
        self.chosen = None;
    }

    pub fn choose(&mut self, id: Option<&str>, offered: &[IssueType]) {
        let Some(id) = id else {
            self.filters.type_id = None;
            self.chosen = None;
            return;
        };
        let found = offered
            .iter()
            .chain(&self.chosen)
            .find(|kind| kind.id == id)
            .cloned();
        if let Some(kind) = found {
            self.filters.type_id = Some(kind.id.clone());
            self.chosen = Some(kind);
        }
    }

    #[must_use]
    pub fn chips(&self, offered: &[IssueType]) -> Vec<TypeChip> {
        let unoffered = self
            .chosen
            .as_ref()
            .filter(|chosen| !offered.iter().any(|kind| kind.id == chosen.id));
        type_chips(
            offered.iter().chain(unoffered),
            self.filters.type_id.as_deref(),
        )
    }

    #[must_use]
    pub fn type_name<'a>(&'a self, offered: &'a [IssueType]) -> Option<&'a str> {
        let chosen = self.chosen.as_ref()?;
        let named = offered.iter().find(|kind| kind.id == chosen.id);
        Some(named.unwrap_or(chosen).name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::value_filters::{LabelMode, Pill};

    fn kind(id: &str, name: &str) -> IssueType {
        IssueType {
            id: id.to_owned(),
            name: name.to_owned(),
            hierarchy_level: Some(0),
            subtask: false,
        }
    }

    fn offered() -> [IssueType; 2] {
        [kind("1", "Bug"), kind("2", "Story")]
    }

    fn narrowed() -> BoardFilters {
        let mut held = BoardFilters::default();
        held.settle("CASE", Some(1));
        held.choose(Some("2"), &offered());
        "login".clone_into(&mut held.filters.text);
        held.filters.values.tick_label("audit");
        held.filters.values.set_mode(LabelMode::All);
        held
    }

    fn state(held: &BoardFilters) -> (Option<&str>, &str, usize, LabelMode) {
        (
            held.filters.type_id.as_deref(),
            held.filters.text.as_str(),
            held.filters.values.count(Pill::Label),
            held.filters.values.label_mode(),
        )
    }

    const SET: (Option<&str>, &str, usize, LabelMode) = (Some("2"), "login", 1, LabelMode::All);
    const IDLE: (Option<&str>, &str, usize, LabelMode) = (None, "", 0, LabelMode::Any);

    #[test]
    fn the_same_board_and_a_load_with_no_board_named_keep_the_set() {
        let mut held = narrowed();

        for board in [Some(1), None, Some(1)] {
            held.settle("CASE", board);
            assert_eq!(state(&held), SET, "{board:?}");
        }
    }

    #[test]
    fn another_board_clears_the_set_even_after_a_load_that_named_none() {
        let mut held = narrowed();
        held.settle("CASE", None);

        held.settle("CASE", Some(2));

        assert_eq!(state(&held), IDLE);
        held.choose(Some("2"), &offered());
        held.settle("CASE", Some(2));
        assert_eq!(held.filters.type_id.as_deref(), Some("2"));
    }

    #[test]
    fn another_project_clears_the_set_and_returning_stays_clear() {
        let mut held = narrowed();

        held.settle("CASE1", None);
        assert_eq!(state(&held), IDLE);
        held.settle("CASE", Some(1));
        assert_eq!(state(&held), IDLE);
    }

    #[test]
    fn a_board_read_after_a_load_with_none_adopts_it_without_clearing() {
        let mut held = BoardFilters::default();
        held.settle("CASE", None);
        held.choose(Some("1"), &offered());

        held.settle("CASE", Some(1));

        assert_eq!(held.filters.type_id.as_deref(), Some("1"));
    }

    #[test]
    fn a_type_is_chosen_only_from_the_offered_ones_or_the_one_already_chosen() {
        let mut held = narrowed();

        held.choose(Some("9"), &offered());
        assert_eq!(held.filters.type_id.as_deref(), Some("2"));
        held.choose(Some("2"), &[]);
        assert_eq!(held.filters.type_id.as_deref(), Some("2"));
        held.choose(Some("1"), &offered());
        assert_eq!(held.filters.type_id.as_deref(), Some("1"));
        held.choose(None, &offered());
        assert_eq!(held.filters.type_id, None);
        assert_eq!(held.type_name(&offered()), None);
    }

    #[test]
    fn a_chosen_type_no_longer_offered_keeps_its_chip_and_its_name() {
        let mut held = narrowed();
        let fewer = [kind("1", "Bug")];

        let chips = held.chips(&fewer);

        let named: Vec<(&str, bool)> = chips
            .iter()
            .map(|chip| (chip.name.as_str(), chip.selected))
            .collect();
        assert_eq!(
            named,
            [("All types", false), ("Bug", false), ("Story", true)]
        );
        assert_eq!(held.type_name(&fewer), Some("Story"));
        held.choose(None, &fewer);
        assert_eq!(held.chips(&fewer).len(), 2);
    }
}
