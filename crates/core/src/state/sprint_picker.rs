use jira_api::Sprint;

use crate::copy;
use crate::state::field_value::Pick;
use crate::state::highlight;
use crate::state::option_list::{ListRow, ListState, NONE_TOKEN};
use crate::state::pick_list::{PickAnswer, PickRead, PickWhat, narrow};
use crate::state::when::{Zone, sprint_dates};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SprintRead {
    Loading,
    Ready(Vec<Sprint>),
    NoBoard,
    Failed(String),
}

#[derive(Debug, Clone, Copy)]
pub struct PickerContext<'a> {
    pub backlog: bool,
    pub ticked: Option<&'a str>,
    pub now: i64,
    pub zone: &'a Zone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Close,
    Move(Option<Sprint>),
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

fn offered(read: &SprintRead) -> Vec<&Sprint> {
    let SprintRead::Ready(sprints) = read else {
        return Vec::new();
    };
    let of = |state: &'static str| sprints.iter().filter(move |sprint| sprint.state == state);
    of("active").chain(of("future")).collect()
}

fn pick_of_sprint(sprint: &Sprint, context: &PickerContext<'_>) -> Pick {
    let dates = sprint_dates(
        sprint.start_date.as_deref(),
        sprint.end_date.as_deref(),
        context.now,
        context.zone,
    );
    Pick {
        token: sprint.id.to_string(),
        label: sprint.name.clone(),
        detail: Some(copy::sprint_detail(sprint.state == "active", dates)),
    }
}

impl SprintPicker {
    #[must_use]
    pub fn open(
        field: &str,
        project: &str,
        context: &PickerContext<'_>,
        serial: u64,
    ) -> (Self, PickRead) {
        let mut picker = Self {
            field: field.to_owned(),
            search: String::new(),
            highlight: None,
            touched: false,
            serial,
            read: SprintRead::Loading,
        };
        picker.settle(context);
        (picker, read_of(project, serial))
    }

    #[must_use]
    pub fn rows(&self, context: &PickerContext<'_>) -> Vec<ListRow> {
        let mut rows = Vec::new();
        if context.backlog && self.search.is_empty() {
            rows.push(ListRow {
                token: NONE_TOKEN.to_owned(),
                label: copy::BACKLOG.to_owned(),
                detail: None,
                pick: None,
            });
        }
        let picks: Vec<Pick> = offered(&self.read)
            .into_iter()
            .map(|sprint| pick_of_sprint(sprint, context))
            .collect();
        rows.extend(
            narrow(&picks, &self.search)
                .into_iter()
                .map(|pick| ListRow {
                    token: pick.token.clone(),
                    label: pick.label.clone(),
                    detail: pick.detail.clone(),
                    pick: Some(pick),
                }),
        );
        rows
    }

    fn tokens(&self, context: &PickerContext<'_>) -> Vec<String> {
        self.rows(context)
            .into_iter()
            .map(|row| row.token)
            .collect()
    }

    #[must_use]
    pub fn state(&self, context: &PickerContext<'_>) -> ListState {
        match &self.read {
            SprintRead::Loading => ListState::Loading,
            SprintRead::Failed(text) => ListState::Failed(text.clone()),
            SprintRead::NoBoard => ListState::NoBoard,
            SprintRead::Ready(_) => {
                if offered(&self.read).is_empty() {
                    ListState::Empty
                } else if self.rows(context).iter().any(|row| row.pick.is_some())
                    || self.search.is_empty()
                {
                    ListState::Rows
                } else {
                    ListState::NoMatches
                }
            }
        }
    }

    fn settle(&mut self, context: &PickerContext<'_>) {
        let tokens = self.tokens(context);
        self.highlight = if self.touched {
            highlight::settle(&tokens, self.highlight.as_deref())
        } else {
            context
                .ticked
                .filter(|ticked| tokens.iter().any(|token| token == ticked))
                .map(str::to_owned)
        };
    }

    pub fn set_search(&mut self, text: &str, context: &PickerContext<'_>) {
        text.clone_into(&mut self.search);
        self.touched = true;
        self.highlight = highlight::settle(&self.tokens(context), None);
    }

    pub fn move_highlight(&mut self, context: &PickerContext<'_>, down: bool) {
        let tokens = self.tokens(context);
        if let Some(token) = highlight::moved(&tokens, self.highlight.as_deref(), down) {
            self.highlight = Some(token);
            self.touched = true;
        }
    }

    pub fn retry(
        &mut self,
        project: &str,
        context: &PickerContext<'_>,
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
        context: &PickerContext<'_>,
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
    pub fn choose(&self, token: &str, context: &PickerContext<'_>) -> Choice {
        if !self.tokens(context).iter().any(|own| own == token) {
            return Choice::Nothing;
        }
        if context.ticked == Some(token) {
            return Choice::Close;
        }
        if token == NONE_TOKEN {
            return Choice::Move(None);
        }
        offered(&self.read)
            .into_iter()
            .find(|sprint| sprint.id.to_string() == token)
            .map_or(Choice::Nothing, |sprint| Choice::Move(Some(sprint.clone())))
    }

    #[must_use]
    pub fn enter(&self, context: &PickerContext<'_>) -> Choice {
        match &self.highlight {
            Some(token) => self.choose(token, context),
            None if self.touched => Choice::Nothing,
            None => Choice::Close,
        }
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
    use crate::state::when::Zone;
    use crate::test_rows::{dated_sprint, sprint};

    const NOW: i64 = 1_795_600_000;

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

    fn context<'a>(backlog: bool, ticked: Option<&'a str>, zone: &'a Zone) -> PickerContext<'a> {
        PickerContext {
            backlog,
            ticked,
            now: NOW,
            zone,
        }
    }

    fn opened(context: &PickerContext<'_>) -> SprintPicker {
        SprintPicker::open("sprint", "CASE", context, 1).0
    }

    fn ready(context: &PickerContext<'_>) -> SprintPicker {
        let mut picker = opened(context);
        picker.hold(1, Ok(PickAnswer::Sprints(world())), context);
        picker
    }

    fn labels(picker: &SprintPicker, context: &PickerContext<'_>) -> Vec<String> {
        picker.rows(context).into_iter().map(|r| r.label).collect()
    }

    #[test]
    fn an_optional_field_lists_backlog_then_the_active_sprint_then_the_future_ones() {
        let zone = Zone::default();
        let context = context(true, Some("14"), &zone);
        let picker = ready(&context);

        let rows = picker.rows(&context);

        assert_eq!(
            labels(&picker, &context),
            ["Backlog", "Sprint 14", "Sprint 15", "Sprint 16"]
        );
        let details: Vec<Option<&str>> = rows.iter().map(|row| row.detail.as_deref()).collect();
        assert_eq!(
            details,
            [
                None,
                Some("active · Nov 17 to Nov 28"),
                Some("No dates yet"),
                Some("No dates yet")
            ]
        );
    }

    #[test]
    fn a_required_field_offers_no_backlog_row_in_any_state() {
        let zone = Zone::default();
        let context = context(false, Some("14"), &zone);
        let mut picker = opened(&context);
        assert_eq!(picker.rows(&context), vec![]);
        picker.hold(1, Err("no".to_owned()), &context);
        assert_eq!(picker.rows(&context), vec![]);
        picker.hold(1, Ok(PickAnswer::Sprints(world())), &context);
        assert_eq!(
            labels(&picker, &context),
            ["Sprint 14", "Sprint 15", "Sprint 16"]
        );
    }

    #[test]
    fn several_active_sprints_lead_in_jiras_order() {
        let zone = Zone::default();
        let context = context(false, None, &zone);
        let mut picker = opened(&context);

        picker.hold(
            1,
            Ok(PickAnswer::Sprints(vec![
                sprint(2, "B", "future"),
                sprint(3, "C", "active"),
                sprint(4, "D", "active"),
            ])),
            &context,
        );

        assert_eq!(labels(&picker, &context), ["C", "D", "B"]);
    }

    #[test]
    fn the_search_matches_the_name_alone_ignoring_case_without_trimming() {
        let zone = Zone::default();
        let context = context(true, None, &zone);
        let listed = |text: &str| {
            let mut picker = ready(&context);
            picker.set_search(text, &context);
            (labels(&picker, &context), picker.state(&context))
        };
        let only_15 = (vec!["Sprint 15".to_owned()], ListState::Rows);
        for text in ["15", "sprint 15", "SPRINT 15", " 15"] {
            assert_eq!(listed(text), only_15, "{text:?}");
        }
        assert_eq!(listed("sprint").0, ["Sprint 14", "Sprint 15", "Sprint 16"]);
        for text in ["15 ", "zzz", "active", "Nov", "backlog"] {
            assert_eq!(listed(text), (vec![], ListState::NoMatches), "{text:?}");
        }
        assert_eq!(listed("").0.len(), 4);
    }

    #[test]
    fn the_messages_stay_while_text_is_typed() {
        let zone = Zone::default();
        let context = context(true, None, &zone);
        let after = |answer: Result<PickAnswer, String>| {
            let mut picker = opened(&context);
            picker.hold(1, answer, &context);
            picker.set_search("x", &context);
            picker.state(&context)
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
    fn untouched_the_ticked_row_is_highlighted_and_enter_closes() {
        let zone = Zone::default();
        let backlog = context(true, Some(NONE_TOKEN), &zone);
        let loading = opened(&backlog);
        assert_eq!(loading.highlight.as_deref(), Some(NONE_TOKEN));
        assert_eq!(loading.enter(&backlog), Choice::Close);

        let in_sprint = context(true, Some("14"), &zone);
        let waiting = opened(&in_sprint);
        assert_eq!(waiting.highlight, None);
        assert_eq!(waiting.enter(&in_sprint), Choice::Close);
        let arrived = ready(&in_sprint);
        assert_eq!(arrived.highlight.as_deref(), Some("14"));
        assert_eq!(arrived.enter(&in_sprint), Choice::Close);

        let other_board = context(true, Some("99"), &zone);
        let elsewhere = ready(&other_board);
        assert_eq!(elsewhere.highlight, None);
        assert_eq!(elsewhere.enter(&other_board), Choice::Close);
    }

    #[test]
    fn untouched_a_read_that_lists_nothing_keeps_the_backlog_tick_or_nothing() {
        let zone = Zone::default();
        for (ticked, highlight) in [(NONE_TOKEN, Some(NONE_TOKEN)), ("14", None)] {
            for answer in [
                Ok(PickAnswer::NoBoard),
                Ok(PickAnswer::Sprints(vec![])),
                Err("failed".to_owned()),
            ] {
                let context = context(true, Some(ticked), &zone);
                let mut picker = opened(&context);
                picker.hold(1, answer, &context);
                assert_eq!(picker.highlight.as_deref(), highlight, "{ticked}");
                assert_eq!(picker.enter(&context), Choice::Close);
            }
        }
    }

    #[test]
    fn a_typed_text_highlights_the_first_row_and_enter_picks_it() {
        let zone = Zone::default();
        let context = context(true, Some("14"), &zone);
        let mut picker = opened(&context);
        picker.set_search("16", &context);
        assert_eq!(picker.highlight, None);
        assert_eq!(picker.enter(&context), Choice::Nothing);

        picker.hold(1, Ok(PickAnswer::Sprints(world())), &context);

        assert_eq!(picker.highlight.as_deref(), Some("16"));
        assert_eq!(
            picker.enter(&context),
            Choice::Move(Some(sprint(16, "Sprint 16", "future")))
        );
        picker.set_search("", &context);
        assert_eq!(picker.highlight.as_deref(), Some(NONE_TOKEN));
        assert_eq!(picker.enter(&context), Choice::Move(None));
        picker.set_search("zzz", &context);
        assert_eq!(picker.enter(&context), Choice::Nothing);
    }

    #[test]
    fn rows_arriving_after_the_arrows_keep_the_backlog_highlight() {
        let zone = Zone::default();
        let context = context(true, Some("14"), &zone);
        let mut picker = opened(&context);
        picker.move_highlight(&context, true);
        assert_eq!(picker.highlight.as_deref(), Some(NONE_TOKEN));

        picker.hold(1, Ok(PickAnswer::Sprints(world())), &context);

        assert_eq!(picker.highlight.as_deref(), Some(NONE_TOKEN));
        assert_eq!(picker.enter(&context), Choice::Move(None));
        picker.move_highlight(&context, true);
        assert_eq!(picker.highlight.as_deref(), Some("14"));
        assert_eq!(picker.enter(&context), Choice::Close);
    }

    #[test]
    fn picking_the_ticked_row_closes_and_another_row_moves() {
        let zone = Zone::default();
        let context = context(true, Some(NONE_TOKEN), &zone);
        let picker = ready(&context);

        assert_eq!(picker.choose(NONE_TOKEN, &context), Choice::Close);
        assert_eq!(
            picker.choose("15", &context),
            Choice::Move(Some(sprint(15, "Sprint 15", "future")))
        );
        assert_eq!(picker.choose("13", &context), Choice::Nothing);
        assert_eq!(picker.choose("77", &context), Choice::Nothing);
    }

    #[test]
    fn try_again_reads_again_only_after_a_failure_and_typing_never_reads() {
        let zone = Zone::default();
        let context = context(true, Some(NONE_TOKEN), &zone);
        let mut serial = 1;
        let mut picker = opened(&context);
        assert_eq!(picker.retry("CASE", &context, &mut serial), None);

        picker.hold(1, Err("down".to_owned()), &context);
        picker.set_search("1", &context);
        assert_eq!(picker.read, SprintRead::Failed("down".to_owned()));
        let read = picker.retry("CASE", &context, &mut serial).unwrap();

        assert_eq!((read.serial, picker.read.clone()), (2, SprintRead::Loading));
        picker.hold(1, Ok(PickAnswer::Sprints(world())), &context);
        assert_eq!(picker.read, SprintRead::Loading);
        picker.hold(2, Ok(PickAnswer::Sprints(world())), &context);
        assert!(matches!(picker.read, SprintRead::Ready(_)));
    }
}
