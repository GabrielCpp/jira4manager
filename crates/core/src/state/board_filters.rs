use crate::state::filter::Filters;
use crate::state::filter_run::FilterRun;

#[derive(Debug, Clone, PartialEq, Eq)]
struct FilterOwner {
    project: String,
    board: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct BoardFilters {
    owner: Option<FilterOwner>,
    pub filters: Filters,
    pub run: FilterRun,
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
        self.run.reset();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::value_filters::{LabelMode, Pill};

    fn narrowed() -> BoardFilters {
        let mut held = BoardFilters::default();
        held.settle("CASE", Some(1));
        held.filters.tick_type("2", &[kind("2")]);
        "login".clone_into(&mut held.filters.text);
        held.filters.values.tick_label("audit");
        held.filters.values.set_mode(LabelMode::All);
        held.run.send(&held.filters.sent());
        held
    }

    fn kind(id: &str) -> jira_api::IssueType {
        jira_api::IssueType {
            id: id.to_owned(),
            name: id.to_owned(),
            hierarchy_level: Some(0),
            subtask: false,
        }
    }

    fn state(held: &BoardFilters) -> (&[String], &str, usize, LabelMode) {
        (
            held.filters.type_ids.as_slice(),
            held.filters.text.as_str(),
            held.filters.values.count(Pill::Label),
            held.filters.values.label_mode(),
        )
    }

    #[test]
    fn the_same_board_and_a_load_with_no_board_named_keep_the_set() {
        let mut held = narrowed();

        for board in [Some(1), None, Some(1)] {
            held.settle("CASE", board);
            assert_eq!(
                state(&held),
                (["2".to_owned()].as_slice(), "login", 1, LabelMode::All),
                "{board:?}"
            );
            assert!(held.run.filtering());
        }
    }

    #[test]
    fn another_board_clears_the_set_and_the_run_even_after_a_load_that_named_none() {
        let mut held = narrowed();
        held.settle("CASE", None);

        held.settle("CASE", Some(2));

        assert_eq!(state(&held), (&[][..], "", 0, LabelMode::Any));
        assert!(held.run.idle());
        assert!(held.run.asked().is_empty());
    }

    #[test]
    fn another_project_clears_the_set_and_returning_stays_clear() {
        let mut held = narrowed();

        held.settle("CASE1", None);
        assert_eq!(state(&held), (&[][..], "", 0, LabelMode::Any));
        held.settle("CASE", Some(1));
        assert_eq!(state(&held), (&[][..], "", 0, LabelMode::Any));
    }

    #[test]
    fn a_board_read_after_a_load_with_none_adopts_it_without_clearing() {
        let mut held = BoardFilters::default();
        held.settle("CASE", None);
        held.filters.tick_type("1", &[kind("1")]);

        held.settle("CASE", Some(1));

        assert_eq!(held.filters.type_ids, ["1".to_owned()]);
    }
}
