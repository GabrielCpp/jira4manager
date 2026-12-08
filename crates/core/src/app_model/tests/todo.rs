use jira_api::IssueRow;

use super::{model, opened, page, request, row, send, toolbar};
use crate::app_model::{AppModel, Cmd, IssuesPage, Msg};
use crate::copy;
use crate::jql::ListQuery;
use crate::snapshot::{Intent, ListId, Pill, Screen};

struct ListAsk {
    generation: u64,
    asked: u64,
    reports_throttle: bool,
}

fn asked_page(cmds: &[Cmd]) -> ListAsk {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::ListPage {
                generation,
                asked,
                reports_throttle,
                ..
            } => Some(ListAsk {
                generation: *generation,
                asked: *asked,
                reports_throttle: *reports_throttle,
            }),
            _ => None,
        })
        .unwrap()
}

fn labelled(key: &str, label: &str) -> IssueRow {
    let mut to_do = row(key, "To Do");
    to_do.fields.labels = vec![label.to_owned()];
    to_do
}

fn land(model: &mut AppModel, at: &ListAsk, rows: Vec<IssueRow>, next: Option<&str>) -> Vec<Cmd> {
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::IssuesToDo,
        generation: at.generation,
        asked: at.asked,
        token: None,
        result: Ok((rows, next.map(str::to_owned))),
    })
}

fn opened_with(open: IssuesPage, to_do: Vec<IssueRow>, next: Option<&str>) -> AppModel {
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(opened(open)),
    });
    let at = asked_page(&cmds);
    land(&mut model, &at, to_do, next);
    model
}

fn cut_off() -> AppModel {
    opened_with(
        page(&["A-1"]),
        vec![labelled("A-10", "ui"), labelled("A-11", "api")],
        Some("t1"),
    )
}

fn whole() -> AppModel {
    opened_with(
        page(&["A-1"]),
        vec![labelled("A-10", "ui"), labelled("A-11", "api")],
        None,
    )
}

fn label_counts(model: &mut AppModel) -> Vec<Option<usize>> {
    send(model, Intent::TogglePill { pill: Pill::Label });
    toolbar(model)
        .filters
        .pills
        .into_iter()
        .find(|pill| pill.pill == Pill::Label)
        .and_then(|pill| pill.list)
        .unwrap()
        .values
        .into_iter()
        .map(|value| value.count)
        .collect()
}

fn throttle_text(model: &AppModel) -> Option<(String, String)> {
    match &model.snapshot().screen {
        Screen::Main(main) => main
            .issues
            .as_ref()?
            .throttle
            .as_ref()
            .map(|line| (line.text.clone(), line.label.clone())),
        _ => None,
    }
}

fn timers(cmds: &[Cmd]) -> Vec<u64> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::StartTimer { generation, .. } => Some(*generation),
            _ => None,
        })
        .collect()
}

fn typed_and_throttled(model: &mut AppModel, seconds: u64) -> (ListAsk, Vec<Cmd>) {
    let cmds = send(
        model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let at = asked_page(&cmds);
    let throttled = model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::IssuesToDo,
        generation: at.generation,
        seconds,
    });
    (at, throttled)
}

#[test]
fn picker_counts_hide_while_the_to_do_group_is_cut_off() {
    let mut model = cut_off();

    let counts = label_counts(&mut model);

    assert_eq!(counts, [None, None, None]);
}

#[test]
fn picker_counts_show_while_the_to_do_group_is_whole_and_unfiltered() {
    let mut model = whole();

    let counts = label_counts(&mut model);

    assert_eq!(counts, [Some(1), Some(1), Some(1)]);
}

#[test]
fn the_view_count_reads_about_when_the_cap_notice_shows_and_exact_otherwise() {
    let capped: Vec<String> = (1..=1_000).map(|n| format!("A-{n}")).collect();
    let keys: Vec<&str> = capped.iter().map(String::as_str).collect();
    let open = IssuesPage {
        next: Some(request("t2")),
        ..page(&keys)
    };
    let model = opened_with(open, vec![row("A-2000", "To Do")], None);

    assert_eq!(
        toolbar(&model).count.as_deref(),
        Some(copy::about_issues(1_001).as_str())
    );
    assert_eq!(
        toolbar(&whole()).count.as_deref(),
        Some(copy::exact_issues(3).as_str())
    );
}

#[test]
fn the_tooltip_shows_the_to_do_jql_and_the_note_only_for_a_jira_list() {
    let jira = toolbar(&cut_off()).filters;
    let local = toolbar(&whole()).filters;

    assert_eq!(
        jira.jql.as_deref(),
        Some(
            ListQuery::todo("A", &["1".to_owned()], None, "")
                .jql()
                .as_str()
        )
    );
    assert_eq!(jira.jql_note.as_deref(), Some(copy::JIRA_COUNT_APPROXIMATE));
    assert_eq!(local.jql_note, None);
}

#[test]
fn only_the_first_page_of_a_filter_search_reports_its_wait() {
    let mut model = cut_off();

    let (at, _) = typed_and_throttled(&mut model, 3);

    assert!(at.reports_throttle);
    let more = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::IssuesToDo,
        },
    );
    assert!(more.is_empty());
}

#[test]
fn a_throttle_wait_counts_down_once_a_second_and_keeps_its_first_label() {
    let mut model = cut_off();
    let (_, cmds) = typed_and_throttled(&mut model, 3);
    let tick = timers(&cmds)[0];
    let first = copy::throttle_line(3);
    assert_eq!(throttle_text(&model), Some((first.clone(), first.clone())));

    let next = model.update(Msg::Timer { generation: tick });

    assert_eq!(timers(&next), [tick]);
    assert_eq!(
        throttle_text(&model),
        Some((copy::throttle_line(2), first.clone()))
    );
    model.update(Msg::Timer { generation: tick });
    let last = model.update(Msg::Timer { generation: tick });
    assert_eq!(timers(&last), Vec::<u64>::new());
    assert_eq!(throttle_text(&model), Some((copy::throttle_line(0), first)));
}

#[test]
fn stop_sends_the_list_stop_resumes_the_first_load_and_clears_the_line() {
    let mut model = cut_off();
    typed_and_throttled(&mut model, 5);

    let cmds = send(
        &mut model,
        Intent::StopThrottle {
            list: ListId::IssuesToDo,
        },
    );

    assert!(matches!(
        cmds.as_slice(),
        [
            Cmd::StopList {
                list: ListId::IssuesToDo
            },
            Cmd::ListPage {
                list: ListId::IssuesToDo,
                token: Some(token),
                ..
            }
        ] if token == "t1"
    ));
    assert_eq!(throttle_text(&model), None);
}

#[test]
fn a_wait_reported_for_a_page_that_is_not_a_filter_raises_no_line() {
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(opened(page(&["A-1"]))),
    });
    let at = asked_page(&cmds);

    let throttled = model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::IssuesToDo,
        generation: at.generation,
        seconds: 20,
    });

    assert!(!at.reports_throttle);
    assert_eq!(timers(&throttled), Vec::<u64>::new());
    assert_eq!(throttle_text(&model), None);
}

fn to_do_keys(model: &AppModel) -> Vec<String> {
    super::groups(model)
        .into_iter()
        .filter(|group| group.head.name == copy::TODO_GROUP)
        .flat_map(|group| group.rows)
        .map(|row| row.key)
        .collect()
}

fn summarised(key: &str, summary: &str) -> IssueRow {
    let mut to_do = row(key, "To Do");
    summary.clone_into(&mut to_do.fields.summary);
    to_do
}

fn filtered_whole(text: &str, rows: Vec<IssueRow>) -> AppModel {
    let mut model = cut_off();
    let cmds = send(
        &mut model,
        Intent::SetFilterText {
            text: text.to_owned(),
        },
    );
    let at = asked_page(&cmds);
    land(&mut model, &at, rows, None);
    model
}

#[test]
fn a_to_do_row_whose_status_the_app_does_not_know_stays_in_the_to_do_group() {
    let model = opened_with(
        page(&["A-1"]),
        vec![row("A-10", "To Do"), row("A-12", "Triage")],
        None,
    );

    assert_eq!(to_do_keys(&model), ["A-10", "A-12"]);
    assert_eq!(super::keys(&model).len(), 3);
}

#[test]
fn a_failed_first_to_do_page_reads_count_unavailable_not_a_number() {
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(opened(page(&["A-1"]))),
    });
    let at = asked_page(&cmds);
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::IssuesToDo,
        generation: at.generation,
        asked: at.asked,
        token: None,
        result: Err(jira_api::JiraError::status(500, Vec::new())),
    });

    let todo = super::groups(&model)
        .into_iter()
        .find(|group| group.head.name == copy::TODO_GROUP)
        .unwrap();
    assert_eq!(todo.head.count_text, copy::COUNT_UNAVAILABLE);
    assert_eq!(
        toolbar(&model).count.as_deref(),
        Some(copy::COUNT_UNAVAILABLE)
    );
}

#[test]
fn a_value_pill_narrows_a_whole_jira_answer() {
    let mut model = filtered_whole("ui", vec![labelled("A-10", "ui"), labelled("A-13", "api")]);
    assert_eq!(to_do_keys(&model), ["A-10", "A-13"]);

    super::pills::tick(&mut model, Pill::Label, "ui");

    assert_eq!(to_do_keys(&model), ["A-10"]);
}

#[test]
fn a_created_to_do_issue_joins_a_jira_answer_only_when_it_matches_its_text() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);

    model.insert_created("A", summarised("A-20", "Unrelated chore"));
    model.insert_created("A", summarised("A-21", "Export the claims"));

    assert_eq!(to_do_keys(&model), ["A-10", "A-21"]);
}

#[test]
fn a_created_to_do_issue_shows_while_the_to_do_group_is_unset() {
    let mut model = whole();
    if let Some(memory) = model.memories.get_mut("A") {
        memory.todo = None;
    }

    model.insert_created("A", summarised("A-20", "Fresh task"));

    assert!(to_do_keys(&model).contains(&"A-20".to_owned()));
}

fn to_do_foot(model: &AppModel) -> Option<crate::snapshot::GroupFoot> {
    super::groups(model)
        .into_iter()
        .find(|group| group.head.name == copy::TODO_GROUP)
        .and_then(|group| group.foot)
}

fn read_back(model: &mut AppModel, key: &str, status_name: &str) {
    model.update(Msg::StatusRead {
        epoch: model.epoch,
        key: key.to_owned(),
        result: Ok(jira_api::IssueStatus {
            key: key.to_owned(),
            fields: jira_api::StatusFields {
                status: crate::test_rows::status(status_name),
                updated: String::new(),
            },
        }),
    });
}

fn fail_filter(model: &mut AppModel, text: &str) {
    let cmds = send(
        model,
        Intent::SetFilterText {
            text: text.to_owned(),
        },
    );
    let at = asked_page(&cmds);
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::IssuesToDo,
        generation: at.generation,
        asked: at.asked,
        token: None,
        result: Err(jira_api::JiraError::status(500, Vec::new())),
    });
}

#[test]
fn an_issue_moved_into_to_do_joins_the_to_do_group() {
    let mut model = whole();

    read_back(&mut model, "A-1", "To Do");

    assert_eq!(to_do_keys(&model), ["A-10", "A-11", "A-1"]);
    assert_eq!(super::keys(&model).len(), 3);
}

#[test]
fn an_issue_moved_into_to_do_stays_out_of_a_jira_answer_it_does_not_match() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);

    read_back(&mut model, "A-1", "To Do");

    assert_eq!(to_do_keys(&model), ["A-10"]);
}

fn past_the_first_run() -> AppModel {
    past_the_first_run_with(opened(page(&["A-1"])))
}

fn past_the_first_run_with(open: crate::app_model::Opened) -> AppModel {
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(open),
    });
    let mut at = asked_page(&cmds);
    for n in 0..10 {
        let cmds = model.update(Msg::ListPage {
            epoch: model.epoch,
            project: "A".to_owned(),
            list: ListId::IssuesToDo,
            generation: at.generation,
            asked: at.asked,
            token: (n > 0).then(|| "more".to_owned()),
            result: Ok((
                vec![row(&format!("A-{}", 100 + n), "To Do")],
                Some("more".to_owned()),
            )),
        });
        if n < 9 {
            at = asked_page(&cmds);
        }
    }
    model
}

#[test]
fn an_issue_moved_into_a_cut_off_to_do_group_counts_in_its_end_line() {
    let mut model = past_the_first_run();

    read_back(&mut model, "A-1", "To Do");

    let keys = to_do_keys(&model);
    assert_eq!(keys.len(), 11);
    assert_eq!(keys.last().map(String::as_str), Some("A-1"));
    let Some(crate::snapshot::GroupFoot::More { line, button }) = to_do_foot(&model) else {
        panic!("expected Load more, got {:?}", to_do_foot(&model));
    };
    assert_eq!(line, copy::shown_of(11, None));
    assert_eq!(button.name, copy::load_more_name(11, None));
}

#[test]
fn an_uncounted_to_do_header_counts_a_row_moved_in() {
    let mut model = past_the_first_run_with(crate::app_model::Opened {
        types: None,
        ..opened(page(&["A-1"]))
    });

    read_back(&mut model, "A-1", "To Do");

    let group = super::groups(&model)
        .into_iter()
        .find(|group| group.head.name == copy::TODO_GROUP)
        .unwrap();
    assert_eq!(group.rows.len(), 11);
    assert_eq!(group.head.count_text, copy::shown_of(11, None));
    assert_eq!(group.head.count_label, copy::issues_shown(11));
    assert_eq!(
        toolbar(&model).count.as_deref(),
        Some(copy::issues_shown(11).as_str())
    );
}

#[test]
fn a_filter_answered_over_a_load_more_press_keeps_the_button_loading() {
    let mut model = past_the_first_run();
    let Some(crate::snapshot::GroupFoot::More { button, .. }) = to_do_foot(&model) else {
        panic!("expected Load more, got {:?}", to_do_foot(&model));
    };
    assert_eq!(button.label, copy::LOAD_MORE);
    send(
        &mut model,
        Intent::LoadMore {
            list: ListId::IssuesToDo,
        },
    );

    send(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );

    let Some(crate::snapshot::GroupFoot::More { button, .. }) = to_do_foot(&model) else {
        panic!("expected the end line, got {:?}", to_do_foot(&model));
    };
    assert_eq!(button.label, copy::LOADING);
    assert!(!button.enabled);
}

#[test]
fn a_whole_to_do_group_narrowed_to_no_row_shows_no_match_in_its_place() {
    let mut model = opened_with(
        page(&["A-1"]),
        vec![
            summarised("A-10", "Fix login"),
            summarised("A-11", "Add export"),
        ],
        None,
    );

    send(
        &mut model,
        Intent::SetFilterText {
            text: "Summary".to_owned(),
        },
    );

    assert_eq!(super::keys(&model), ["A-1"]);
    assert_eq!(
        to_do_foot(&model),
        Some(crate::snapshot::GroupFoot::NoMatch {
            line: copy::NO_MATCH.to_owned(),
        })
    );
}

#[test]
fn a_created_to_do_issue_joins_by_the_query_the_list_answered_after_a_failed_filter() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);
    fail_filter(&mut model, "gateway");

    model.insert_created("A", summarised("A-20", "Gateway chore"));
    model.insert_created("A", summarised("A-21", "Export the claims"));

    assert_eq!(to_do_keys(&model), ["A-10", "A-21"]);
}

#[test]
fn no_match_over_a_capped_open_search_does_not_say_the_to_do_search_was_capped() {
    let capped: Vec<String> = (1..=1_000).map(|n| format!("A-{n}")).collect();
    let keys: Vec<&str> = capped.iter().map(String::as_str).collect();
    let open = IssuesPage {
        next: Some(request("t2")),
        ..page(&keys)
    };
    let mut model = opened_with(open, vec![row("A-2000", "To Do")], Some("t1"));
    let cmds = send(
        &mut model,
        Intent::SetFilterText {
            text: "zebra".to_owned(),
        },
    );
    let at = asked_page(&cmds);

    land(&mut model, &at, Vec::new(), None);

    match super::shown(&model).1 {
        crate::snapshot::IssuesState::NoMatch {
            line, cap_notice, ..
        } => {
            assert_eq!(line, copy::NO_MATCH);
            assert!(cap_notice);
        }
        other => panic!("expected no match, got {other:?}"),
    }
}
