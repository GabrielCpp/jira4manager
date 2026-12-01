use jira_api::Sprint;

use crate::snapshot::SectionKey;
use crate::state::backlog::{Destination, destinations, section_heads};
use crate::state::field_value::Pick;
use crate::state::highlight;
use crate::state::option_list::{ListRow, ListState, NONE_TOKEN, pick_row};
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, narrow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SprintRead {
    Loading,
    Ready(Vec<Sprint>),
    NoBoard,
    Failed(String),
}

#[derive(Debug, Clone, Copy)]
pub struct PickerContext {
    pub backlog: bool,
    pub current: SectionKey,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Move(Destination),
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintPicker {
    pub field: String,
    pub search: String,
    pub highlight: Option<String>,
    pub touched: bool,
    pub serial: u64,
    pub read: SprintRead,
}

fn token_of(destination: &Destination) -> String {
    destination
        .sprint()
        .map_or_else(|| NONE_TOKEN.to_owned(), |id| id.to_string())
}

impl SprintPicker {
    #[must_use]
    pub fn open(field: &str, project: &str, serial: u64) -> (Self, PickRead) {
        let picker = Self {
            field: field.to_owned(),
            search: String::new(),
            highlight: None,
            touched: false,
            serial,
            read: SprintRead::Loading,
        };
        (picker, read_of(project, serial))
    }

    fn offered(&self, context: PickerContext) -> Vec<Destination> {
        let heads = match &self.read {
            SprintRead::Ready(sprints) => section_heads(sprints),
            SprintRead::Loading | SprintRead::NoBoard | SprintRead::Failed(_) => Vec::new(),
        };
        let mut offered = destinations(&heads, context.current, context.now);
        offered.retain(|destination| context.backlog || destination.to != SectionKey::Backlog);
        offered
    }

    #[must_use]
    pub fn rows(&self, context: PickerContext) -> Vec<ListRow> {
        let (backlog, sprints): (Vec<_>, Vec<_>) = self
            .offered(context)
            .into_iter()
            .partition(|destination| destination.to == SectionKey::Backlog);
        let picks: Vec<Pick> = sprints
            .into_iter()
            .map(|destination| Pick {
                token: token_of(&destination),
                label: destination.name,
                detail: Some(destination.detail),
            })
            .collect();
        let mut rows: Vec<ListRow> = narrow(&picks, &self.search).iter().map(pick_row).collect();
        if self.search.is_empty() {
            rows.extend(backlog.into_iter().map(|destination| ListRow {
                token: token_of(&destination),
                label: destination.name,
                detail: Some(destination.detail),
                pick: None,
            }));
        }
        rows
    }

    fn tokens(&self, context: PickerContext) -> Vec<String> {
        self.rows(context)
            .into_iter()
            .map(|row| row.token)
            .collect()
    }

    #[must_use]
    pub fn state(&self, context: PickerContext) -> ListState {
        match &self.read {
            SprintRead::Loading => ListState::Loading,
            SprintRead::Failed(text) => ListState::Failed(text.clone()),
            SprintRead::NoBoard => ListState::NoBoard,
            SprintRead::Ready(_) if self.offered(context).is_empty() => ListState::Empty,
            SprintRead::Ready(_) if self.rows(context).is_empty() => ListState::NoMatches,
            SprintRead::Ready(_) => ListState::Rows,
        }
    }

    fn settle(&mut self, context: PickerContext) {
        let tokens = self.tokens(context);
        self.highlight = if self.touched {
            highlight::settle(&tokens, self.highlight.as_deref())
        } else if matches!(self.read, SprintRead::Ready(_)) {
            tokens.into_iter().next()
        } else {
            None
        };
    }

    pub fn set_search(&mut self, text: &str, context: PickerContext) {
        text.clone_into(&mut self.search);
        self.touched = true;
        self.highlight = highlight::settle(&self.tokens(context), None);
    }

    pub fn move_highlight(&mut self, context: PickerContext, down: bool) {
        let tokens = self.tokens(context);
        if let Some(token) = highlight::moved(&tokens, self.highlight.as_deref(), down) {
            self.highlight = Some(token);
            self.touched = true;
        }
    }

    pub fn retry(
        &mut self,
        project: &str,
        context: PickerContext,
        serial: &mut u64,
    ) -> Option<PickRead> {
        if !matches!(self.read, SprintRead::Failed(_)) {
            return None;
        }
        *serial += 1;
        self.serial = *serial;
        self.read = SprintRead::Loading;
        self.settle(context);
        Some(read_of(project, *serial))
    }

    pub fn hold(
        &mut self,
        serial: u64,
        answer: Result<PickAnswer, String>,
        context: PickerContext,
    ) {
        if self.serial != serial {
            return;
        }
        self.read = match answer {
            Ok(PickAnswer::Sprints(sprints)) => SprintRead::Ready(sprints),
            Ok(PickAnswer::NoBoard) => SprintRead::NoBoard,
            Ok(PickAnswer::Picks(_)) => return,
            Err(text) => SprintRead::Failed(text),
        };
        self.settle(context);
    }

    #[must_use]
    pub fn choose(&self, token: &str, context: PickerContext) -> Choice {
        if !self.tokens(context).iter().any(|own| own == token) {
            return Choice::Nothing;
        }
        self.offered(context)
            .into_iter()
            .find(|destination| token_of(destination) == token)
            .map_or(Choice::Nothing, Choice::Move)
    }

    #[must_use]
    pub fn enter(&self, context: PickerContext) -> Choice {
        self.highlight
            .as_deref()
            .map_or(Choice::Nothing, |token| self.choose(token, context))
    }
}

fn read_of(project: &str, serial: u64) -> PickRead {
    PickRead {
        serial,
        what: PickWhat::Sprints {
            project: project.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::{dated_sprint, sprint};

    const NOW: i64 = 1_795_600_000;
    const CURRENT: SectionKey = SectionKey::Sprint(15);

    fn world() -> Vec<Sprint> {
        vec![
            sprint(15, "Sprint 15", "future"),
            dated_sprint(
                14,
                "Sprint 14",
                "active",
                "2026-11-17T09:00:00.000Z",
                "2026-11-28T09:00:00.000Z",
            ),
            sprint(13, "Sprint 13", "closed"),
            sprint(16, "Sprint 16", "future"),
        ]
    }

    fn context(backlog: bool, current: SectionKey) -> PickerContext {
        PickerContext {
            backlog,
            current,
            now: NOW,
        }
    }

    fn opened() -> SprintPicker {
        SprintPicker::open("sprint", "CASE", 1).0
    }

    fn ready(context: PickerContext) -> SprintPicker {
        let mut picker = opened();
        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);
        picker
    }

    fn labels(picker: &SprintPicker, context: PickerContext) -> Vec<String> {
        picker.rows(context).into_iter().map(|r| r.label).collect()
    }

    fn moved(choice: Choice) -> SectionKey {
        match choice {
            Choice::Move(destination) => destination.to,
            Choice::Nothing => panic!("nothing was chosen"),
        }
    }

    #[test]
    fn the_other_sprints_are_listed_in_section_order_then_backlog_with_their_details() {
        let context = context(true, CURRENT);
        let picker = ready(context);

        let details: Vec<Option<String>> = picker
            .rows(context)
            .into_iter()
            .map(|row| row.detail)
            .collect();

        assert_eq!(
            labels(&picker, context),
            ["Sprint 14", "Sprint 16", "Backlog"]
        );
        assert_eq!(
            details,
            ["active, on the board", "No dates yet", "no sprint"]
                .map(|detail| Some(detail.to_owned()))
        );
    }

    #[test]
    fn a_backlog_issue_is_offered_every_sprint_and_no_backlog() {
        let context = context(true, SectionKey::Backlog);

        assert_eq!(
            labels(&ready(context), context),
            ["Sprint 14", "Sprint 15", "Sprint 16"]
        );
        assert_eq!(opened().rows(context), vec![]);
    }

    #[test]
    fn a_required_field_offers_no_backlog_row_in_any_state() {
        let context = context(false, CURRENT);
        let mut picker = opened();
        assert_eq!(picker.rows(context), vec![]);
        picker.hold(1, Err("no".to_owned()), context);
        assert_eq!(picker.rows(context), vec![]);
        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);
        assert_eq!(labels(&picker, context), ["Sprint 14", "Sprint 16"]);
    }

    #[test]
    fn several_active_sprints_lead_in_jiras_order() {
        let context = context(false, SectionKey::Backlog);
        let mut picker = opened();

        picker.hold(
            1,
            Ok(PickAnswer::Sprints(vec![
                sprint(2, "B", "future"),
                sprint(3, "C", "active"),
                sprint(4, "D", "active"),
            ])),
            context,
        );

        assert_eq!(labels(&picker, context), ["C", "D", "B"]);
    }

    #[test]
    fn the_search_matches_the_name_alone_ignoring_case_without_trimming() {
        let context = context(true, SectionKey::Sprint(14));
        let listed = |text: &str| {
            let mut picker = ready(context);
            picker.set_search(text, context);
            (labels(&picker, context), picker.state(context))
        };
        let only_15 = (vec!["Sprint 15".to_owned()], ListState::Rows);
        for text in ["15", "sprint 15", "SPRINT 15", " 15"] {
            assert_eq!(listed(text), only_15, "{text:?}");
        }
        assert_eq!(listed("sprint").0, ["Sprint 15", "Sprint 16"]);
        for text in ["15 ", "zzz", "active", "No dates", "backlog"] {
            assert_eq!(listed(text), (vec![], ListState::NoMatches), "{text:?}");
        }
        assert_eq!(listed("").0.len(), 3);
    }

    #[test]
    fn the_messages_stay_while_text_is_typed() {
        let context = context(false, SectionKey::Backlog);
        let after = |answer: Result<PickAnswer, String>| {
            let mut picker = opened();
            picker.hold(1, answer, context);
            picker.set_search("x", context);
            picker.state(context)
        };
        assert_eq!(after(Ok(PickAnswer::NoBoard)), ListState::NoBoard);
        assert_eq!(after(Ok(PickAnswer::Sprints(vec![]))), ListState::Empty);
        assert_eq!(
            after(Ok(PickAnswer::Sprints(vec![sprint(1, "C", "closed")]))),
            ListState::Empty
        );
        assert_eq!(
            after(Err("failed".to_owned())),
            ListState::Failed("failed".to_owned())
        );
    }

    #[test]
    fn a_read_is_empty_only_when_it_leaves_no_destination() {
        let only = |current: SectionKey, backlog: bool| {
            let context = context(backlog, current);
            let mut picker = opened();
            picker.hold(
                1,
                Ok(PickAnswer::Sprints(vec![sprint(15, "Sprint 15", "future")])),
                context,
            );
            picker.state(context)
        };

        assert_eq!(only(CURRENT, true), ListState::Rows);
        assert_eq!(only(CURRENT, false), ListState::Empty);
        assert_eq!(only(SectionKey::Backlog, true), ListState::Rows);
    }

    #[test]
    fn untouched_the_first_destination_is_highlighted_once_the_read_lands() {
        let context = context(true, CURRENT);
        let waiting = opened();
        assert_eq!(waiting.highlight, None);
        assert_eq!(waiting.enter(context), Choice::Nothing);

        let arrived = ready(context);

        assert_eq!(arrived.highlight.as_deref(), Some("14"));
        assert_eq!(moved(arrived.enter(context)), SectionKey::Sprint(14));
    }

    #[test]
    fn untouched_a_read_that_lists_nothing_highlights_nothing() {
        let context = context(true, CURRENT);
        for answer in [Ok(PickAnswer::NoBoard), Err("failed".to_owned())] {
            let mut picker = opened();
            picker.hold(1, answer, context);
            assert_eq!(picker.highlight, None);
            assert_eq!(picker.enter(context), Choice::Nothing);
        }
    }

    #[test]
    fn a_typed_text_highlights_the_first_row_and_enter_picks_it() {
        let context = context(true, SectionKey::Sprint(14));
        let mut picker = opened();
        picker.set_search("16", context);
        assert_eq!(picker.highlight, None);
        assert_eq!(picker.enter(context), Choice::Nothing);

        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);

        assert_eq!(picker.highlight.as_deref(), Some("16"));
        assert_eq!(moved(picker.enter(context)), SectionKey::Sprint(16));
        picker.set_search("", context);
        assert_eq!(picker.highlight.as_deref(), Some("15"));
        picker.set_search("zzz", context);
        assert_eq!(picker.enter(context), Choice::Nothing);
    }

    #[test]
    fn rows_arriving_after_the_arrows_keep_the_backlog_highlight() {
        let context = context(true, CURRENT);
        let mut picker = opened();
        picker.move_highlight(context, true);
        assert_eq!(picker.highlight.as_deref(), Some(NONE_TOKEN));

        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);

        assert_eq!(picker.highlight.as_deref(), Some(NONE_TOKEN));
        assert_eq!(moved(picker.enter(context)), SectionKey::Backlog);
    }

    #[test]
    fn only_an_offered_destination_is_chosen() {
        let context = context(true, CURRENT);
        let picker = ready(context);

        assert_eq!(
            moved(picker.choose(NONE_TOKEN, context)),
            SectionKey::Backlog
        );
        assert_eq!(moved(picker.choose("16", context)), SectionKey::Sprint(16));
        for token in ["15", "13", "77"] {
            assert_eq!(picker.choose(token, context), Choice::Nothing, "{token}");
        }
    }

    #[test]
    fn try_again_reads_again_only_after_a_failure_and_typing_never_reads() {
        let context = context(true, CURRENT);
        let mut serial = 1;
        let mut picker = opened();
        assert_eq!(picker.retry("CASE", context, &mut serial), None);

        picker.hold(1, Err("down".to_owned()), context);
        picker.set_search("1", context);
        assert_eq!(picker.read, SprintRead::Failed("down".to_owned()));
        let read = picker.retry("CASE", context, &mut serial).unwrap();

        assert_eq!((read.serial, picker.read.clone()), (2, SprintRead::Loading));
        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);
        assert_eq!(picker.read, SprintRead::Loading);
        picker.hold(2, Ok(PickAnswer::Sprints(world())), context);
        assert!(matches!(picker.read, SprintRead::Ready(_)));
    }
}
