use jira_api::{IssueRow, JiraError, Priority};

use super::{edit, issues_opened, kind, load_generation, model, opened, row, send, toolbar};
use crate::app_model::{AppModel, Cmd, Msg, Opened};
use crate::copy;
use crate::jql::ListQuery;
use crate::snapshot::{GroupFoot, GroupView, Intent, ListId, Pill, Screen, ViewKind};
use crate::state::groups::GroupKind;
use crate::state::issues_group::Taken;

struct ListAsk {
    kind: GroupKind,
    generation: u64,
    asked: u64,
    token: Option<String>,
    text: Option<String>,
    jql: String,
    reports_throttle: bool,
}

fn asked(cmds: &[Cmd], kind: GroupKind) -> Option<ListAsk> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::ListPage {
            list: ListId::Issues(listed),
            generation,
            asked,
            query,
            token,
            reports_throttle,
            ..
        } if *listed == kind => Some(ListAsk {
            kind,
            generation: *generation,
            asked: *asked,
            token: token.clone(),
            text: query.text.clone(),
            jql: query.jql(),
            reports_throttle: *reports_throttle,
        }),
        _ => None,
    })
}

fn asked_page(cmds: &[Cmd]) -> ListAsk {
    asked(cmds, GroupKind::ToDo).unwrap()
}

fn counted(cmds: &[Cmd], kind: GroupKind) -> Option<u64> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::ListCount {
            list: ListId::Issues(listed),
            generation,
            ..
        } if *listed == kind => Some(*generation),
        _ => None,
    })
}

fn labelled(key: &str, label: &str) -> IssueRow {
    let mut to_do = row(key, "To Do");
    to_do.fields.labels = vec![label.to_owned()];
    to_do
}

fn ranked(mut issue: IssueRow, id: &str) -> IssueRow {
    issue.fields.priority = Some(Priority {
        id: id.to_owned(),
        name: format!("P{id}"),
    });
    issue
}

fn answer(
    model: &mut AppModel,
    at: &ListAsk,
    result: Result<(Vec<IssueRow>, Option<String>), JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(at.kind),
        generation: at.generation,
        asked: at.asked,
        token: at.token.clone(),
        result,
        tries_spent: false,
    })
}

fn land(model: &mut AppModel, at: &ListAsk, rows: Vec<IssueRow>, next: Option<&str>) -> Vec<Cmd> {
    answer(model, at, Ok((rows, next.map(str::to_owned))))
}

fn count(model: &mut AppModel, kind: GroupKind, generation: u64, result: Result<u64, JiraError>) {
    model.update(Msg::ListCount {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(kind),
        generation,
        result,
    });
}

fn opened_cmds(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(opened()),
    })
}

fn opened_with(progress: Vec<IssueRow>, to_do: Vec<IssueRow>, next: Option<&str>) -> AppModel {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let progress_at = asked(&cmds, GroupKind::InProgress).unwrap();
    land(&mut model, &progress_at, progress, None);
    land(&mut model, &asked_page(&cmds), to_do, next);
    model
}

fn progress_rows(keys: &[&str]) -> Vec<IssueRow> {
    keys.iter().map(|key| row(key, "In Progress")).collect()
}

fn cut_off() -> AppModel {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    cut_off_from(model, &cmds)
}

fn cut_off_from(mut model: AppModel, cmds: &[Cmd]) -> AppModel {
    let progress_at = asked(cmds, GroupKind::InProgress).unwrap();
    land(&mut model, &progress_at, progress_rows(&["A-1"]), None);
    end_with_a_token(
        &mut model,
        asked_page(cmds),
        vec![labelled("A-10", "ui"), labelled("A-11", "api")],
    );
    model
}

fn end_with_a_token(model: &mut AppModel, first: ListAsk, mut rows: Vec<IssueRow>) {
    let mut at = first;
    for _ in 0..9 {
        let next = land(model, &at, std::mem::take(&mut rows), Some("t1"));
        at = asked_page(&next);
    }
    land(model, &at, Vec::new(), Some("t1"));
}

fn whole() -> AppModel {
    opened_with(
        progress_rows(&["A-1"]),
        vec![labelled("A-10", "ui"), labelled("A-11", "api")],
        None,
    )
}

fn run_to_cut_off(model: &mut AppModel, at: ListAsk, prefix: &str) -> Vec<Cmd> {
    let mut at = at;
    let mut all = Vec::new();
    for n in 0..10 {
        let cmds = land(
            model,
            &at,
            vec![row(
                &format!("{prefix}{}", 100 + n),
                if at.kind == GroupKind::ToDo {
                    "To Do"
                } else {
                    "In Progress"
                },
            )],
            Some("more"),
        );
        if n < 9 {
            at = asked(&cmds, at.kind).unwrap();
        }
        all.extend(cmds);
    }
    all
}

fn both_cut_off() -> (AppModel, u64, u64) {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let progress = run_to_cut_off(
        &mut model,
        asked(&cmds, GroupKind::InProgress).unwrap(),
        "A-",
    );
    let to_do = run_to_cut_off(&mut model, asked_page(&cmds), "A-2");
    let progress_count = counted(&progress, GroupKind::InProgress).unwrap();
    let to_do_count = counted(&to_do, GroupKind::ToDo).unwrap();
    (model, progress_count, to_do_count)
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
    let cmds = edit(
        model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let at = asked_page(&cmds);
    let throttled = model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(GroupKind::ToDo),
        generation: at.generation,
        seconds,
    });
    (at, throttled)
}

fn group(model: &AppModel, kind: GroupKind) -> Option<GroupView> {
    super::groups(model)
        .into_iter()
        .find(|group| group.list == ListId::Issues(kind))
}

fn group_keys(model: &AppModel, kind: GroupKind) -> Vec<String> {
    group(model, kind)
        .map(|group| group.rows.into_iter().map(|row| row.key).collect())
        .unwrap_or_default()
}

fn to_do_keys(model: &AppModel) -> Vec<String> {
    group_keys(model, GroupKind::ToDo)
}

fn head_text(model: &AppModel, kind: GroupKind) -> String {
    group(model, kind).unwrap().head.count_text
}

fn view_count(model: &AppModel) -> String {
    toolbar(model).count.unwrap()
}

fn summarised(key: &str, summary: &str) -> IssueRow {
    let mut to_do = row(key, "To Do");
    summary.clone_into(&mut to_do.fields.summary);
    to_do
}

fn filtered_whole(text: &str, rows: Vec<IssueRow>) -> AppModel {
    let mut model = cut_off();
    let cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: text.to_owned(),
        },
    );
    let at = asked_page(&cmds);
    land(&mut model, &at, rows, None);
    model
}

fn to_do_foot(model: &AppModel) -> Option<GroupFoot> {
    group(model, GroupKind::ToDo).and_then(|group| group.foot)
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
    let cmds = edit(
        model,
        Intent::SetFilterText {
            text: text.to_owned(),
        },
    );
    let at = asked_page(&cmds);
    answer(model, &at, Err(JiraError::status(500, Vec::new())));
}

fn past_the_first_run_with(open: crate::app_model::Opened) -> AppModel {
    let mut model = model();
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(open),
    });
    land(
        &mut model,
        &asked(&cmds, GroupKind::InProgress).unwrap(),
        progress_rows(&["A-1"]),
        None,
    );
    run_to_cut_off(&mut model, asked_page(&cmds), "A-");
    model
}

fn past_the_first_run() -> AppModel {
    past_the_first_run_with(opened())
}

#[test]
fn picker_counts_hide_while_the_to_do_group_is_cut_off() {
    let mut model = cut_off();

    let counts = label_counts(&mut model);

    assert_eq!(counts, [None, None, None]);
}

#[test]
fn picker_counts_show_while_every_group_is_whole_and_unfiltered() {
    let mut model = whole();

    let counts = label_counts(&mut model);

    assert_eq!(counts, [Some(1), Some(1), Some(1)]);
}

#[test]
fn picker_counts_hide_while_the_in_progress_group_is_cut_off_and_to_do_is_whole() {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    land(
        &mut model,
        &asked(&cmds, GroupKind::InProgress).unwrap(),
        vec![labelled("A-1", "ui")],
        Some("t1"),
    );
    land(
        &mut model,
        &asked_page(&cmds),
        vec![labelled("A-10", "ui")],
        None,
    );

    let counts = label_counts(&mut model);

    assert!(counts.iter().all(Option::is_none));
}

#[test]
fn the_view_count_sums_the_headers_about_while_a_group_counts_and_exact_when_all_are_whole() {
    let (mut model, progress, to_do) = both_cut_off();
    assert_eq!(view_count(&model), copy::COUNTING);
    assert_eq!(head_text(&model, GroupKind::InProgress), copy::COUNTING);

    count(&mut model, GroupKind::InProgress, progress, Ok(1_020));
    assert_eq!(view_count(&model), copy::COUNTING);
    count(&mut model, GroupKind::ToDo, to_do, Ok(3_980));

    assert_eq!(view_count(&model), copy::about_issues(5_000));
    assert_eq!(head_text(&model, GroupKind::InProgress), copy::about(1_020));
    assert_eq!(view_count(&whole()), copy::exact_issues(3));
}

#[test]
fn a_failed_count_reads_count_unavailable_in_its_header_and_the_view_count() {
    let (mut model, progress, to_do) = both_cut_off();
    count(&mut model, GroupKind::ToDo, to_do, Ok(3_980));

    count(
        &mut model,
        GroupKind::InProgress,
        progress,
        Err(JiraError::status(500, Vec::new())),
    );

    assert_eq!(
        head_text(&model, GroupKind::InProgress),
        copy::COUNT_UNAVAILABLE
    );
    assert_eq!(view_count(&model), copy::COUNT_UNAVAILABLE);
    assert_eq!(group_keys(&model, GroupKind::InProgress).len(), 10);
}

#[test]
fn the_tooltip_lists_each_jira_filtered_groups_jql_in_group_order_with_the_note() {
    let (mut model, _, _) = both_cut_off();
    edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let jira = toolbar(&model).filters;
    let local = toolbar(&whole()).filters;

    let ids = ["1".to_owned()];
    let progress = ListQuery::of(GroupKind::InProgress, "A", &ids, None, "export").jql();
    let to_do = ListQuery::of(GroupKind::ToDo, "A", &ids, None, "export").jql();
    assert_eq!(jira.jql, Some(format!("{progress}\n{to_do}")));
    assert_eq!(jira.jql_note.as_deref(), Some(copy::JIRA_COUNT_APPROXIMATE));
    assert_eq!(local.jql_note, None);
}

#[test]
fn the_tooltip_shows_the_to_do_jql_alone_while_only_to_do_asks_jira() {
    let jira = toolbar(&cut_off()).filters;

    assert_eq!(
        jira.jql.as_deref(),
        Some(
            ListQuery::of(GroupKind::ToDo, "A", &["1".to_owned()], None, "")
                .jql()
                .as_str()
        )
    );
}

#[test]
fn every_cut_off_group_dims_at_the_change_asks_jira_after_the_pause_and_a_whole_group_narrows_on_screen()
 {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            summarised("A-10", "Export timeout"),
            summarised("A-11", "Login"),
        ],
        None,
    );
    let mut model_cut = cut_off();

    let whole_cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let cut_cmds = send(
        &mut model_cut,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );

    assert!(asked(&whole_cmds, GroupKind::ToDo).is_none());
    assert!(asked(&whole_cmds, GroupKind::InProgress).is_none());
    assert_eq!(super::pause_timer(&whole_cmds), None);
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
    assert_eq!(to_do_keys(&model), ["A-10"]);
    assert!(asked(&cut_cmds, GroupKind::ToDo).is_none());
    assert!(group(&model_cut, GroupKind::ToDo).unwrap().dimmed);
    assert!(group(&model_cut, GroupKind::ToDo).unwrap().head.busy);
    assert_eq!(view_count(&model_cut), copy::FILTERING);
    let tick = super::pause_timer(&cut_cmds).unwrap();
    let ended = model_cut.update(Msg::Timer { generation: tick });
    assert!(asked(&ended, GroupKind::ToDo).is_some());
    assert!(asked(&ended, GroupKind::InProgress).is_none());
    assert!(group(&model_cut, GroupKind::ToDo).unwrap().dimmed);
}

#[test]
fn only_the_first_page_of_a_filter_search_reports_its_wait() {
    let mut model = cut_off();

    let (at, _) = typed_and_throttled(&mut model, 3);

    assert!(at.reports_throttle);
    let more = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Issues(GroupKind::ToDo),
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
fn one_throttle_line_serves_every_group_with_the_first_label_and_the_latest_wait() {
    let (mut model, _, _) = both_cut_off();
    let cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let progress = asked(&cmds, GroupKind::InProgress).unwrap();
    let to_do = asked_page(&cmds);
    let throttled = |model: &mut AppModel, at: &ListAsk, seconds| {
        model.update(Msg::ListThrottled {
            epoch: model.epoch,
            project: "A".to_owned(),
            list: ListId::Issues(at.kind),
            generation: at.generation,
            seconds,
        })
    };

    throttled(&mut model, &progress, 20);
    throttled(&mut model, &to_do, 12);

    let first = copy::throttle_line(20);
    assert_eq!(
        throttle_text(&model),
        Some((copy::throttle_line(12), first))
    );
    assert!(group(&model, GroupKind::InProgress).unwrap().dimmed);
    assert!(group(&model, GroupKind::ToDo).unwrap().dimmed);
}

#[test]
fn stop_sends_the_list_stop_offers_load_more_at_the_kept_token_and_clears_the_line() {
    let mut model = cut_off();
    typed_and_throttled(&mut model, 5);

    let cmds = send(&mut model, Intent::StopThrottle);

    assert!(matches!(
        cmds.first(),
        Some(Cmd::StopList {
            list: ListId::Issues(GroupKind::ToDo),
            counts: false,
        })
    ));
    assert!(asked(&cmds, GroupKind::ToDo).is_none());
    assert_eq!(throttle_text(&model), None);
    let Some(GroupFoot::More { button, .. }) = to_do_foot(&model) else {
        panic!("expected Load more, got {:?}", to_do_foot(&model));
    };
    assert_eq!(button.label, copy::LOAD_MORE);
    assert!(button.enabled);
    let more = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Issues(GroupKind::ToDo),
        },
    );
    assert_eq!(asked_page(&more).token.as_deref(), Some("t1"));
}

#[test]
fn stop_ends_every_pending_filter_search_and_keeps_each_groups_rows() {
    let (mut model, _, _) = both_cut_off();
    let cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );
    let progress = asked(&cmds, GroupKind::InProgress).unwrap();
    model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(GroupKind::InProgress),
        generation: progress.generation,
        seconds: 20,
    });
    land(
        &mut model,
        &asked_page(&cmds),
        vec![summarised("A-50", "Export")],
        None,
    );

    let stopped = send(&mut model, Intent::StopThrottle);

    assert!(stopped.iter().any(|cmd| matches!(
        cmd,
        Cmd::StopList {
            list: ListId::Issues(GroupKind::InProgress),
            counts: false,
        }
    )));
    assert!(!stopped.iter().any(|cmd| matches!(
        cmd,
        Cmd::StopList {
            list: ListId::Issues(GroupKind::ToDo),
            ..
        }
    )));
    assert_eq!(throttle_text(&model), None);
    assert_eq!(group_keys(&model, GroupKind::InProgress).len(), 10);
    assert_eq!(to_do_keys(&model), ["A-50"]);
}

#[test]
fn a_wait_reported_for_a_page_that_is_not_a_filter_raises_no_line() {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let at = asked_page(&cmds);

    let throttled = model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(GroupKind::ToDo),
        generation: at.generation,
        seconds: 20,
    });

    assert!(!at.reports_throttle);
    assert_eq!(timers(&throttled), Vec::<u64>::new());
    assert_eq!(throttle_text(&model), None);
}

#[test]
fn a_to_do_row_whose_status_the_app_does_not_know_stays_in_the_to_do_group() {
    let model = opened_with(
        progress_rows(&["A-1"]),
        vec![row("A-10", "To Do"), row("A-12", "Triage")],
        None,
    );

    assert_eq!(to_do_keys(&model), ["A-10", "A-12"]);
    assert_eq!(super::keys(&model).len(), 3);
}

#[test]
fn a_failed_first_page_shows_its_failure_in_that_group_alone() {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    answer(
        &mut model,
        &asked(&cmds, GroupKind::InProgress).unwrap(),
        Err(JiraError::status(500, Vec::new())),
    );
    land(
        &mut model,
        &asked_page(&cmds),
        vec![row("A-10", "To Do")],
        None,
    );

    let progress = group(&model, GroupKind::InProgress).unwrap();
    assert!(matches!(
        progress.foot,
        Some(GroupFoot::Failed { ref retry_name, .. })
            if retry_name == &copy::try_again_name(copy::IN_PROGRESS_GROUP)
    ));
    assert_eq!(progress.head.count_text, copy::COUNT_UNAVAILABLE);
    assert_eq!(to_do_keys(&model), ["A-10"]);
    assert_eq!(super::banner(&model), None);
    assert_eq!(view_count(&model), copy::exact_issues(1));

    let again = send(
        &mut model,
        Intent::RetryList {
            list: ListId::Issues(GroupKind::InProgress),
        },
    );
    let retried = asked(&again, GroupKind::InProgress).unwrap();
    assert_eq!(retried.token, None);
}

fn failed_in_progress() -> AppModel {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    answer(
        &mut model,
        &asked(&cmds, GroupKind::InProgress).unwrap(),
        Err(JiraError::status(500, Vec::new())),
    );
    end_with_a_token(&mut model, asked_page(&cmds), vec![row("A-10", "To Do")]);
    model
}

fn typed(model: &mut AppModel, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SetFilterText {
            text: text.to_owned(),
        },
    )
}

fn retry_in_progress(model: &mut AppModel) -> Vec<Cmd> {
    send(
        model,
        Intent::RetryList {
            list: ListId::Issues(GroupKind::InProgress),
        },
    )
}

fn end_pause(model: &mut AppModel, cmds: &[Cmd]) -> Vec<Cmd> {
    let generation = super::pause_timer(cmds).unwrap();
    model.update(Msg::Timer { generation })
}

#[test]
fn try_again_inside_a_pause_asks_nothing_and_the_pause_end_asks_only_the_new_filters() {
    let mut model = failed_in_progress();

    let typed_cmds = typed(&mut model, "export");
    let again = retry_in_progress(&mut model);

    assert!(asked(&again, GroupKind::InProgress).is_none());
    assert!(group(&model, GroupKind::InProgress).unwrap().dimmed);
    let ended = end_pause(&mut model, &typed_cmds);
    let at = asked(&ended, GroupKind::InProgress).unwrap();
    assert_eq!(at.text.as_deref(), Some("export"));
    assert_eq!(at.token, None);
    assert!(group(&model, GroupKind::InProgress).unwrap().dimmed);
}

#[test]
fn try_again_after_a_pause_that_ends_on_the_shown_filters_restarts_the_failed_group() {
    let mut model = failed_in_progress();

    typed(&mut model, "x");
    let last = typed(&mut model, "");
    assert!(asked(&retry_in_progress(&mut model), GroupKind::InProgress).is_none());
    let ended = end_pause(&mut model, &last);

    assert!(asked(&ended, GroupKind::InProgress).is_none());
    assert!(matches!(
        group(&model, GroupKind::InProgress).unwrap().foot,
        Some(GroupFoot::Failed { .. })
    ));
    let at = asked(&retry_in_progress(&mut model), GroupKind::InProgress).unwrap();
    assert_eq!(at.text, None);
    assert_eq!(at.token, None);
}

fn progress_cut_off_to_do_whole() -> AppModel {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    run_to_cut_off(
        &mut model,
        asked(&cmds, GroupKind::InProgress).unwrap(),
        "A-",
    );
    land(
        &mut model,
        &asked_page(&cmds),
        vec![summarised("A-10", "Export timeout")],
        None,
    );
    model
}

#[test]
fn a_refresh_that_lands_cut_off_inside_a_pause_waits_for_the_pause_with_the_other_groups() {
    let mut model = progress_cut_off_to_do_whole();
    let stamp = model.next_generation();
    let refreshed = model.refresh_groups("A", stamp);
    let to_do_refresh = asked_page(&refreshed);

    let typed_cmds = typed(&mut model, "export");
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
    let landed = run_to_cut_off(&mut model, to_do_refresh, "A-3");

    assert!(
        landed
            .iter()
            .all(|cmd| !matches!(cmd, Cmd::ListPage { query, .. } if query.text.is_some()))
    );
    assert!(group(&model, GroupKind::ToDo).unwrap().dimmed);
    let ended = end_pause(&mut model, &typed_cmds);
    assert_eq!(
        asked(&ended, GroupKind::ToDo).unwrap().text.as_deref(),
        Some("export")
    );
    assert_eq!(
        asked(&ended, GroupKind::InProgress)
            .unwrap()
            .text
            .as_deref(),
        Some("export")
    );
}

#[test]
fn a_refresh_that_lands_cut_off_inside_a_pause_leaves_a_group_loading_under_the_typed_filters() {
    let mut model = progress_cut_off_to_do_whole();
    let stamp = model.next_generation();
    let refreshed = model.refresh_groups("A", stamp);
    let to_do_refresh = asked_page(&refreshed);
    let typed_cmds = typed(&mut model, "export");
    let generation = model.next_generation();
    let query = {
        let group = model
            .memories
            .get("A")
            .and_then(|memory| memory.groups.get(GroupKind::InProgress))
            .unwrap();
        ListQuery::of(GroupKind::InProgress, "A", &group.scope, None, "export")
    };
    model
        .memories
        .get_mut("A")
        .and_then(|memory| memory.groups.get_mut(GroupKind::InProgress))
        .unwrap()
        .filter(query, generation, false);

    let landed = run_to_cut_off(&mut model, to_do_refresh, "A-3");

    assert!(!landed.iter().any(|cmd| matches!(
        cmd,
        Cmd::StopList {
            list: ListId::Issues(GroupKind::InProgress),
            ..
        }
    )));
    let ended = end_pause(&mut model, &typed_cmds);
    assert_eq!(
        asked(&ended, GroupKind::ToDo).unwrap().text.as_deref(),
        Some("export")
    );
}

#[test]
fn a_pause_that_ends_on_the_shown_filters_restarts_the_refresh_it_stopped() {
    let (mut model, _, _) = both_cut_off();
    let stamp = model.next_generation();
    let refreshed = model.refresh_groups("A", stamp);
    assert!(asked(&refreshed, GroupKind::ToDo).is_some());

    typed(&mut model, "x");
    let last = typed(&mut model, "");
    let ended = end_pause(&mut model, &last);

    let again = asked(&ended, GroupKind::ToDo).unwrap();
    assert_eq!(again.text, None);
    assert_eq!(again.token, None);
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
}

fn load_more_is_pressable(model: &AppModel) -> bool {
    matches!(
        to_do_foot(model),
        Some(GroupFoot::More { button, .. }) if button.enabled && button.label == copy::LOAD_MORE
    )
}

#[test]
fn load_more_waits_for_the_refresh_a_pause_restarted_and_returns_with_its_answer() {
    let (mut model, _, _) = both_cut_off();
    assert!(load_more_is_pressable(&model));
    let stamp = model.next_generation();
    model.refresh_groups("A", stamp);

    typed(&mut model, "x");
    let last = typed(&mut model, "");
    assert!(!load_more_is_pressable(&model));
    let ended = end_pause(&mut model, &last);

    let again = asked(&ended, GroupKind::ToDo).unwrap();
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
    assert!(!load_more_is_pressable(&model));
    run_to_cut_off(&mut model, again, "A-3");
    assert!(load_more_is_pressable(&model));
}

#[test]
fn try_again_after_a_failed_filter_search_asks_the_typed_filters() {
    let mut model = failed_in_progress();
    let typed_cmds = typed(&mut model, "export");
    let ended = end_pause(&mut model, &typed_cmds);
    let search = asked(&ended, GroupKind::InProgress).unwrap();
    answer(&mut model, &search, Err(JiraError::status(500, Vec::new())));
    assert!(matches!(
        group(&model, GroupKind::InProgress).unwrap().foot,
        Some(GroupFoot::Failed { .. })
    ));

    let again = asked(&retry_in_progress(&mut model), GroupKind::InProgress).unwrap();

    assert_eq!(again.text.as_deref(), Some("export"));
    assert_eq!(again.token, None);
}

#[test]
fn a_refresh_started_inside_the_pause_under_the_shown_filters_leaves_its_group_alone() {
    let (mut model, _, _) = both_cut_off();
    typed(&mut model, "x");
    let last = typed(&mut model, "");
    let stamp = model.next_generation();
    let refreshed = model.refresh_groups("A", stamp);

    let landed = run_to_cut_off(&mut model, asked_page(&refreshed), "A-3");

    assert!(!landed.iter().any(|cmd| matches!(
        cmd,
        Cmd::StopList {
            list: ListId::Issues(GroupKind::ToDo),
            ..
        }
    )));
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
    let ended = end_pause(&mut model, &last);
    assert!(asked(&ended, GroupKind::ToDo).is_none());
}

#[test]
fn a_value_pill_on_a_whole_jira_answer_asks_jira_again_and_shows_its_answer() {
    let mut model = filtered_whole("ui", vec![labelled("A-10", "ui"), labelled("A-13", "api")]);
    assert_eq!(to_do_keys(&model), ["A-10", "A-13"]);

    let ticked = super::pills::tick(&mut model, Pill::Label, "ui");

    assert!(group(&model, GroupKind::ToDo).unwrap().dimmed);
    assert_eq!(to_do_keys(&model), ["A-10", "A-13"]);
    let ended = end_pause(&mut model, &ticked);
    let ask = asked_page(&ended);
    assert!(ask.jql.contains("labels in (\"ui\")"), "{}", ask.jql);
    assert!(ask.jql.contains("text ~ \"ui\""), "{}", ask.jql);
    land(&mut model, &ask, vec![labelled("A-10", "ui")], None);
    assert_eq!(to_do_keys(&model), ["A-10"]);
}

#[test]
fn a_created_to_do_issue_joins_a_jira_answer_only_when_it_matches_its_text() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);

    model.insert_created("A", &summarised("A-20", "Unrelated chore"));
    model.insert_created("A", &summarised("A-21", "Export the claims"));

    assert_eq!(to_do_keys(&model), ["A-21", "A-10"]);
}

#[test]
fn a_created_issue_sits_above_the_first_loaded_row_of_its_priority_or_lower() {
    let mut model = opened_with(
        vec![
            ranked(row("A-1", "In Progress"), "1"),
            ranked(row("A-2", "In Progress"), "3"),
        ],
        vec![ranked(row("A-10", "To Do"), "2")],
        None,
    );

    let cmds_before = model.insert_created("A", &ranked(row("A-30", "In Progress"), "3"));
    model.insert_created("A", &ranked(row("A-31", "To Do"), "5"));

    assert_eq!(cmds_before, Some(Taken::Shown));
    assert_eq!(
        group_keys(&model, GroupKind::InProgress),
        ["A-1", "A-30", "A-2"]
    );
    assert_eq!(to_do_keys(&model), ["A-10", "A-31"]);
    assert_eq!(view_count(&model), copy::exact_issues(5));
}

#[test]
fn a_created_issue_raises_a_counted_header_by_one_and_keeps_counting_or_unavailable() {
    let (mut model, progress, to_do) = both_cut_off();
    count(&mut model, GroupKind::InProgress, progress, Ok(1_020));

    model.insert_created("A", &row("A-30", "In Progress"));
    model.insert_created("A", &row("A-31", "To Do"));

    assert_eq!(head_text(&model, GroupKind::InProgress), copy::about(1_021));
    assert_eq!(head_text(&model, GroupKind::ToDo), copy::COUNTING);
    count(&mut model, GroupKind::ToDo, to_do, Ok(3_980));
    assert_eq!(head_text(&model, GroupKind::ToDo), copy::about(3_980));

    let (mut failed, progress, _) = both_cut_off();
    count(
        &mut failed,
        GroupKind::InProgress,
        progress,
        Err(JiraError::status(500, Vec::new())),
    );
    failed.insert_created("A", &row("A-30", "In Progress"));
    assert_eq!(
        head_text(&failed, GroupKind::InProgress),
        copy::COUNT_UNAVAILABLE
    );
}

#[test]
fn the_priority_order_an_issue_read_brings_places_a_custom_priority_no_row_shows() {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            ranked(row("A-10", "To Do"), "1"),
            ranked(row("A-11", "To Do"), "5"),
        ],
        None,
    );
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-1".to_owned(),
    }));
    let generation = model.pane.as_ref().unwrap().generation;
    let mut read = super::detail("A-1", "Summary of A-1");
    read.editmeta = serde_json::from_value(serde_json::json!({ "fields": { "priority": {
        "name": "Priority",
        "schema": { "type": "priority", "system": "priority" },
        "allowedValues": [{ "id": "10001", "name": "Urgent" }, { "id": "1" }, { "id": "5" }],
    }}}))
    .unwrap();
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(read),
    });

    model.insert_created("A", &ranked(row("A-30", "To Do"), "10001"));

    assert_eq!(
        group_keys(&model, GroupKind::ToDo),
        ["A-30", "A-10", "A-11"]
    );
}

fn stamped_read(summary: &str, (id, name): (&str, &str), updated: i64) -> jira_api::IssueDetail {
    let mut read = super::detail("A-11", summary);
    read.fields.values.insert(
        "priority".to_owned(),
        serde_json::json!({ "id": id, "name": name }),
    );
    read.fields.values.insert(
        "updated".to_owned(),
        serde_json::json!(jira_api::format_jira_time(updated)),
    );
    read
}

#[test]
fn a_row_read_in_the_pane_while_in_hidden_done_returns_with_the_read_fields() {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            ranked(row("A-10", "To Do"), "2"),
            ranked(row("A-11", "To Do"), "5"),
        ],
        None,
    );
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-11".to_owned(),
    }));
    let generation = model.pane.as_ref().unwrap().generation;
    read_back(&mut model, "A-11", "Done");
    assert_eq!(group_keys(&model, GroupKind::ToDo), ["A-10"]);
    let read = stamped_read("Renamed in Jira", ("1", "Highest"), 2_000);
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(read),
    });

    read_back(&mut model, "A-11", "To Do");

    assert_eq!(group_keys(&model, GroupKind::ToDo), ["A-11", "A-10"]);
    let to_do = model.memories["A"].groups.get(GroupKind::ToDo).unwrap();
    assert_eq!(to_do.shown.rows.rows()[0].fields.summary, "Renamed in Jira");
}

fn in_hidden_done_with_its_pane_reading() -> (AppModel, u64) {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            ranked(row("A-10", "To Do"), "2"),
            ranked(row("A-11", "To Do"), "5"),
        ],
        None,
    );
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-11".to_owned(),
    }));
    let generation = model.pane.as_ref().unwrap().generation;
    read_back(&mut model, "A-11", "Done");
    (model, generation)
}

fn save_then_land_read(
    model: &mut AppModel,
    generation: u64,
    save: crate::state::issue_list::RowPatch,
    read: jira_api::IssueDetail,
) -> String {
    model.keep("A-11", save);
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(read),
    });
    read_back(model, "A-11", "To Do");
    assert_eq!(group_keys(model, GroupKind::ToDo), ["A-11", "A-10"]);
    let to_do = model.memories["A"].groups.get(GroupKind::ToDo).unwrap();
    to_do.shown.rows.rows()[0].fields.summary.clone()
}

#[test]
fn saves_that_end_while_the_read_is_out_outlast_the_older_read_of_a_row_in_hidden_done() {
    for local_stamp in [1_000, 3_000] {
        let (mut model, generation) = in_hidden_done_with_its_pane_reading();
        let save = crate::state::issue_list::RowPatch {
            summary: Some("Saved title".to_owned()),
            updated: Some(jira_api::format_jira_time(local_stamp)),
            values: vec![crate::state::issue_list::RowValue::Priority(Some(
                Priority {
                    id: "1".to_owned(),
                    name: "Highest".to_owned(),
                },
            ))],
            ..Default::default()
        };
        let read = stamped_read("Title before the save", ("5", "Lowest"), 2_000);

        let summary = save_then_land_read(&mut model, generation, save, read);

        assert_eq!(summary, "Saved title");
    }
}

#[test]
fn a_read_with_a_colleagues_change_reaches_a_row_in_hidden_done_whatever_the_local_clock() {
    let (mut model, generation) = in_hidden_done_with_its_pane_reading();
    let save = crate::state::issue_list::RowPatch {
        summary: Some("Saved title".to_owned()),
        updated: Some(jira_api::format_jira_time(3_001)),
        ..Default::default()
    };
    let read = stamped_read("Saved title", ("1", "Highest"), 3_000);

    let summary = save_then_land_read(&mut model, generation, save, read);

    assert_eq!(summary, "Saved title");
}

#[test]
fn a_late_done_page_of_a_replaced_generation_leaves_a_row_in_hidden_done_as_it_left() {
    let mut stamped = ranked(row("A-11", "To Do"), "5");
    stamped.fields.updated = jira_api::format_jira_time(1_500);
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![ranked(row("A-10", "To Do"), "2"), stamped],
        None,
    );
    read_back(&mut model, "A-11", "Done");
    let replaced = asked(
        &model.update(Msg::Intent(Intent::ToggleShowDone)),
        GroupKind::Done,
    )
    .unwrap();
    model.update(Msg::Intent(Intent::ToggleShowDone));
    model.update(Msg::Intent(Intent::ToggleShowDone));
    let mut late = ranked(row("A-11", "Done"), "1");
    late.fields.summary = "Stale summary".to_owned();
    late.fields.updated = jira_api::format_jira_time(1_000);
    land(&mut model, &replaced, vec![late], None);

    read_back(&mut model, "A-11", "To Do");

    let to_do = model.memories["A"].groups.get(GroupKind::ToDo).unwrap();
    let returned = to_do.shown.rows.rows().iter().find(|row| row.key == "A-11");
    assert_eq!(returned.unwrap().fields.summary, "Summary of A-11");
}

#[test]
fn a_pane_read_leaves_the_newer_copy_a_later_page_brought_on_the_list_row() {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            ranked(row("A-10", "To Do"), "2"),
            ranked(row("A-11", "To Do"), "5"),
        ],
        None,
    );
    model.update(Msg::Intent(Intent::SelectIssue {
        key: "A-11".to_owned(),
    }));
    let generation = model.pane.as_ref().unwrap().generation;
    model.keep(
        "A-11",
        crate::state::issue_list::RowPatch {
            summary: Some("Saved title".to_owned()),
            ..Default::default()
        },
    );
    let asked = model.next_generation();
    let refreshed = asked_page(&model.refresh_groups("A", asked));
    let mut newer = ranked(row("A-11", "To Do"), "5");
    newer.fields.summary = "Colleague's title".to_owned();
    land(
        &mut model,
        &refreshed,
        vec![ranked(row("A-10", "To Do"), "2"), newer],
        None,
    );
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(stamped_read(
            "Title before the save",
            ("5", "Lowest"),
            2_000,
        )),
    });

    let to_do = model.memories["A"].groups.get(GroupKind::ToDo).unwrap();
    let listed = to_do.shown.rows.rows().iter().find(|row| row.key == "A-11");
    assert_eq!(listed.unwrap().fields.summary, "Colleague's title");
}

#[test]
fn a_done_issue_created_before_the_done_page_lands_takes_its_place_among_the_landed_rows() {
    let mut model = whole();
    let cmds = model.update(Msg::Intent(Intent::ToggleShowDone));
    let done_at = asked(&cmds, GroupKind::Done).unwrap();

    model.insert_created("A", &ranked(row("A-30", "Done"), "3"));
    land(
        &mut model,
        &done_at,
        vec![
            ranked(row("A-20", "Done"), "1"),
            ranked(row("A-21", "Done"), "3"),
            ranked(row("A-22", "Done"), "5"),
        ],
        None,
    );

    assert_eq!(
        group_keys(&model, GroupKind::Done),
        ["A-20", "A-30", "A-21", "A-22"]
    );
}

#[test]
fn a_created_done_issue_with_show_done_off_changes_nothing() {
    let mut model = whole();
    let before = super::main(&model);

    let placed = model.insert_created("A", &row("A-30", "Done"));

    assert_eq!(placed, None);
    assert_eq!(super::main(&model), before);
}

#[test]
fn an_issue_moved_into_to_do_leaves_in_progress_and_joins_the_to_do_group() {
    let mut model = whole();

    read_back(&mut model, "A-1", "To Do");

    assert_eq!(to_do_keys(&model), ["A-1", "A-10", "A-11"]);
    assert!(group(&model, GroupKind::InProgress).is_none());
    assert_eq!(super::keys(&model).len(), 3);
}

#[test]
fn a_move_across_cut_off_groups_moves_both_counts_and_keeps_the_view_count() {
    let (mut model, progress, to_do) = both_cut_off();
    count(&mut model, GroupKind::InProgress, progress, Ok(1_020));
    count(&mut model, GroupKind::ToDo, to_do, Ok(3_980));

    read_back(&mut model, "A-100", "To Do");

    assert_eq!(head_text(&model, GroupKind::InProgress), copy::about(1_019));
    assert_eq!(head_text(&model, GroupKind::ToDo), copy::about(3_981));
    assert_eq!(view_count(&model), copy::about_issues(5_000));
    assert_eq!(to_do_keys(&model)[0], "A-100");
}

#[test]
fn a_move_into_done_with_show_done_off_leaves_the_view() {
    let mut model = whole();

    read_back(&mut model, "A-10", "Done");

    assert_eq!(to_do_keys(&model), ["A-11"]);
    assert!(group(&model, GroupKind::Done).is_none());
    assert_eq!(view_count(&model), copy::exact_issues(2));
}

#[test]
fn a_move_within_one_category_keeps_the_row_and_every_count() {
    let mut model = whole();

    read_back(&mut model, "A-10", "Backlog");

    assert_eq!(to_do_keys(&model), ["A-10", "A-11"]);
    assert_eq!(view_count(&model), copy::exact_issues(3));
}

#[test]
fn a_move_of_a_row_no_shown_group_holds_changes_no_group() {
    let mut model = whole();
    let before = super::keys(&model);

    read_back(&mut model, "A-99", "In Progress");

    assert_eq!(super::keys(&model), before);
    assert_eq!(view_count(&model), copy::exact_issues(3));
}

#[test]
fn an_issue_moved_into_to_do_stays_out_of_a_jira_answer_it_does_not_match() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);

    read_back(&mut model, "A-1", "To Do");

    assert_eq!(to_do_keys(&model), ["A-10"]);
}

#[test]
fn an_issue_moved_into_a_cut_off_to_do_group_counts_in_its_end_line() {
    let mut model = past_the_first_run();

    read_back(&mut model, "A-1", "To Do");

    let keys = to_do_keys(&model);
    assert_eq!(keys.len(), 11);
    assert_eq!(keys.first().map(String::as_str), Some("A-1"));
    let Some(GroupFoot::More { line, button }) = to_do_foot(&model) else {
        panic!("expected Load more, got {:?}", to_do_foot(&model));
    };
    assert_eq!(line, copy::shown_of(11, None));
    assert_eq!(
        button.name,
        copy::load_more_name(copy::TODO_GROUP, 11, None)
    );
}

#[test]
fn an_uncounted_to_do_header_counts_a_row_moved_in() {
    let mut model = past_the_first_run_with(crate::app_model::Opened {
        types: None,
        ..opened()
    });

    read_back(&mut model, "A-1", "To Do");

    let to_do = group(&model, GroupKind::ToDo).unwrap();
    assert_eq!(to_do.rows.len(), 11);
    assert_eq!(to_do.head.count_text, copy::shown_of(11, None));
    assert_eq!(to_do.head.count_label, copy::issues_shown(11));
    assert_eq!(
        toolbar(&model).count.as_deref(),
        Some(copy::issues_shown(11).as_str())
    );
}

#[test]
fn a_filter_change_over_a_load_more_press_holds_the_button_on_load_more() {
    let mut model = past_the_first_run();
    let Some(GroupFoot::More { button, .. }) = to_do_foot(&model) else {
        panic!("expected Load more, got {:?}", to_do_foot(&model));
    };
    assert_eq!(button.label, copy::LOAD_MORE);
    send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Issues(GroupKind::ToDo),
        },
    );

    edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );

    let Some(GroupFoot::More { button, .. }) = to_do_foot(&model) else {
        panic!("expected the end line, got {:?}", to_do_foot(&model));
    };
    assert_eq!(button.label, copy::LOAD_MORE);
    assert!(!button.enabled);
}

#[test]
fn load_more_adds_to_its_own_group_alone() {
    let (mut model, _, _) = both_cut_off();
    let before = to_do_keys(&model);

    let cmds = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Issues(GroupKind::InProgress),
        },
    );

    let more = asked(&cmds, GroupKind::InProgress).unwrap();
    assert_eq!(more.token.as_deref(), Some("more"));
    assert!(asked(&cmds, GroupKind::ToDo).is_none());
    land(&mut model, &more, vec![row("A-500", "In Progress")], None);
    assert_eq!(group_keys(&model, GroupKind::InProgress).len(), 11);
    assert_eq!(to_do_keys(&model), before);
}

#[test]
fn each_load_more_names_its_group() {
    let (model, _, _) = both_cut_off();

    let Some(GroupFoot::More { button, .. }) = group(&model, GroupKind::InProgress).unwrap().foot
    else {
        panic!("expected Load more");
    };

    assert_eq!(
        button.name,
        copy::load_more_name(copy::IN_PROGRESS_GROUP, 10, None)
    );
}

#[test]
fn a_whole_to_do_group_narrowed_to_no_row_shows_no_match_in_its_place() {
    let mut model = opened_with(
        progress_rows(&["A-1"]),
        vec![
            summarised("A-10", "Fix login"),
            summarised("A-11", "Add export"),
        ],
        None,
    );

    edit(
        &mut model,
        Intent::SetFilterText {
            text: "Summary".to_owned(),
        },
    );

    assert_eq!(super::keys(&model), ["A-1"]);
    assert_eq!(
        to_do_foot(&model),
        Some(GroupFoot::NoMatch {
            line: copy::NO_MATCH.to_owned(),
        })
    );
}

#[test]
fn a_group_with_no_row_is_left_out_and_to_do_shows_its_empty_state() {
    let no_progress = opened_with(Vec::new(), vec![row("A-10", "To Do")], None);
    let no_to_do = opened_with(progress_rows(&["A-1"]), Vec::new(), None);
    let none = opened_with(Vec::new(), Vec::new(), None);

    assert!(group(&no_progress, GroupKind::InProgress).is_none());
    assert_eq!(
        group(&no_to_do, GroupKind::ToDo).unwrap().foot,
        Some(GroupFoot::Empty {
            line: copy::NO_TO_DO_ISSUES.to_owned(),
        })
    );
    assert_eq!(view_count(&no_to_do), copy::exact_issues(1));
    assert!(matches!(
        super::shown(&none).1,
        crate::snapshot::IssuesState::Empty { .. }
    ));
}

#[test]
fn a_created_to_do_issue_joins_by_the_query_the_list_answered_after_a_failed_filter() {
    let mut model = filtered_whole("export", vec![summarised("A-10", "Export fails")]);
    fail_filter(&mut model, "gateway");

    model.insert_created("A", &summarised("A-20", "Gateway chore"));
    model.insert_created("A", &summarised("A-21", "Export the claims"));

    assert_eq!(to_do_keys(&model), ["A-21", "A-10"]);
}

#[test]
fn a_filter_answered_in_one_group_and_failed_in_a_cut_off_one_reads_the_sum_of_headers() {
    let (mut model, progress, to_do) = both_cut_off();
    count(&mut model, GroupKind::InProgress, progress, Ok(1_020));
    count(&mut model, GroupKind::ToDo, to_do, Ok(3_980));
    let cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: "export".to_owned(),
        },
    );

    land(
        &mut model,
        &asked(&cmds, GroupKind::InProgress).unwrap(),
        vec![summarised("A-50", "Export")],
        None,
    );
    answer(
        &mut model,
        &asked_page(&cmds),
        Err(JiraError::status(500, Vec::new())),
    );

    assert_eq!(view_count(&model), copy::about_issues(3_981));
    assert_eq!(to_do_keys(&model).len(), 10);
}

#[test]
fn no_match_over_every_whole_jira_answer_reads_the_no_match_line() {
    let mut model = cut_off();
    let cmds = edit(
        &mut model,
        Intent::SetFilterText {
            text: "zebra".to_owned(),
        },
    );

    land(&mut model, &asked_page(&cmds), Vec::new(), None);

    match super::shown(&model).1 {
        crate::snapshot::IssuesState::NoMatch { line, .. } => assert_eq!(line, copy::NO_MATCH),
        other => panic!("expected no match, got {other:?}"),
    }
}

#[test]
fn a_count_still_out_is_stopped_when_the_filter_answer_replaces_the_rows() {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let progress = asked(&cmds, GroupKind::InProgress).unwrap();
    land(&mut model, &progress, vec![], None);
    typed(&mut model, "export");
    let mut at = asked_page(&cmds);
    let mut last = Vec::new();
    for _ in 0..10 {
        last = land(&mut model, &at, vec![], Some("t1"));
        at = asked(&last, GroupKind::ToDo).unwrap_or(at);
    }
    assert!(counted(&last, GroupKind::ToDo).is_some());
    assert_eq!(at.text.as_deref(), Some("export"));

    let answered = land(&mut model, &at, vec![row("A-10", "To Do")], None);

    assert!(matches!(
        answered.first(),
        Some(Cmd::StopList {
            list: ListId::Issues(GroupKind::ToDo),
            counts: true,
        })
    ));
}

#[test]
fn show_done_beside_a_cut_off_group_opens_with_the_filters() {
    let mut model = cut_off();
    typed(&mut model, "export");

    let cmds = model.update(Msg::Intent(Intent::ToggleShowDone));

    let done = asked(&cmds, GroupKind::Done).unwrap();
    assert_eq!(done.text.as_deref(), Some("export"));
}

fn export() -> Intent {
    Intent::SetFilterText {
        text: "export".to_owned(),
    }
}

fn refreshing(model: &mut AppModel) -> u64 {
    send(model, Intent::Refresh);
    load_generation(model)
}

#[test]
fn a_filter_search_sent_during_a_refresh_leaves_the_other_groups_their_re_read() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    let searched = edit(&mut model, export());
    assert!(asked(&searched, GroupKind::ToDo).is_some());

    let cmds = issues_opened(&mut model, "A", read);

    let progress = asked(&cmds, GroupKind::InProgress).unwrap();
    assert_eq!(progress.text, None);
    assert!(asked(&cmds, GroupKind::ToDo).is_none());
}

#[test]
fn a_group_halted_in_its_first_run_resumes_though_a_filter_search_left_before_the_read() {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let progress = asked(&cmds, GroupKind::InProgress).unwrap();
    land(&mut model, &progress, progress_rows(&["A-1"]), Some("p1"));
    end_with_a_token(&mut model, asked_page(&cmds), vec![row("A-10", "To Do")]);
    send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Epics,
        },
    );
    send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Issues,
        },
    );
    let read = load_generation(&model);
    let searched = edit(&mut model, export());
    assert!(asked(&searched, GroupKind::ToDo).is_some());

    let cmds = issues_opened(&mut model, "A", read);

    let resumed = asked(&cmds, GroupKind::InProgress).unwrap();
    assert_eq!(resumed.text, None);
    assert!(asked(&cmds, GroupKind::ToDo).is_none());
}

#[test]
fn a_filter_search_answered_during_a_refresh_is_not_sent_again_by_the_read() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    let searched = edit(&mut model, export());
    land(&mut model, &asked_page(&searched), Vec::new(), None);

    let cmds = issues_opened(&mut model, "A", read);

    assert!(asked(&cmds, GroupKind::ToDo).is_none());
    assert!(asked(&cmds, GroupKind::InProgress).is_some());
}

#[test]
fn try_again_on_a_refused_filter_during_a_refresh_leaves_the_other_groups_their_re_read() {
    let mut model = cut_off();
    let searched = edit(&mut model, export());
    answer(
        &mut model,
        &asked_page(&searched),
        Err(JiraError::status(400, vec!["Bad query.".to_owned()])),
    );
    let read = refreshing(&mut model);
    let again = send(&mut model, Intent::TryFilterAgain);
    assert!(asked(&again, GroupKind::ToDo).is_some());

    let cmds = issues_opened(&mut model, "A", read);

    assert!(asked(&cmds, GroupKind::InProgress).is_some());
    assert!(asked(&cmds, GroupKind::ToDo).is_none());
}

fn cleared() -> Intent {
    Intent::SetFilterText {
        text: String::new(),
    }
}

fn read_with(model: &mut AppModel, read: u64, types: &[(&str, &str)]) -> Vec<Cmd> {
    let types = types.iter().map(|(id, name)| kind(id, name)).collect();
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: read,
        result: Ok(Opened {
            types: Some(types),
            ..opened()
        }),
    })
}

#[test]
fn a_filter_search_withdrawn_before_the_read_lands_leaves_the_group_its_re_read() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    edit(&mut model, export());
    let withdrawn = send(&mut model, cleared());

    let mut cmds = issues_opened(&mut model, "A", read);
    cmds.extend(end_pause(&mut model, &withdrawn));

    assert_eq!(asked_page(&cmds).text, None);
}

#[test]
fn a_filter_search_withdrawn_after_the_read_landed_leaves_the_group_its_re_read() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    edit(&mut model, export());
    issues_opened(&mut model, "A", read);

    let cmds = edit(&mut model, cleared());

    assert_eq!(asked_page(&cmds).text, None);
}

#[test]
fn a_filter_search_that_failed_during_a_refresh_leaves_the_group_its_re_read() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    let searched = edit(&mut model, export());
    answer(
        &mut model,
        &asked_page(&searched),
        Err(JiraError::Unreachable),
    );

    let cmds = issues_opened(&mut model, "A", read);

    assert_eq!(asked_page(&cmds).text.as_deref(), Some("export"));
}

#[test]
fn a_filter_refused_during_a_refresh_re_reads_the_shown_list_and_is_not_sent_again() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    refuse(&mut model, export());

    let cmds = issues_opened(&mut model, "A", read);
    let re_read = asked_page(&cmds);
    assert_eq!(re_read.text, None);
    let landed = land(
        &mut model,
        &re_read,
        vec![summarised("A-12", "Export")],
        None,
    );

    assert!(asked(&landed, GroupKind::ToDo).is_none());
    assert_eq!(to_do_keys(&model), ["A-12"]);
}

#[test]
fn the_next_refresh_after_a_stop_sends_the_filters_again() {
    let mut model = cut_off();
    typed_and_throttled(&mut model, 5);
    send(&mut model, Intent::StopThrottle);
    let read = refreshing(&mut model);

    let cmds = issues_opened(&mut model, "A", read);

    assert_eq!(asked_page(&cmds).text.as_deref(), Some("export"));
}

#[test]
fn a_search_sent_before_the_refresh_does_not_stand_for_its_re_read() {
    let mut model = cut_off();
    let searched = edit(&mut model, export());
    let read = refreshing(&mut model);
    land(&mut model, &asked_page(&searched), Vec::new(), None);

    let cmds = issues_opened(&mut model, "A", read);

    assert_eq!(asked_page(&cmds).text.as_deref(), Some("export"));
}

#[test]
fn a_searched_group_takes_the_issue_types_the_read_brings_back() {
    for answered in [false, true] {
        let mut model = cut_off();
        let read = refreshing(&mut model);
        let searched = edit(&mut model, export());
        if answered {
            land(&mut model, &asked_page(&searched), Vec::new(), None);
        }

        let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Story")]);

        let at = asked_page(&cmds);
        assert_eq!(at.text.as_deref(), Some("export"), "{answered}");
        assert!(at.jql.contains("issuetype in (1, 2)"), "{}", at.jql);
    }
}

#[test]
fn a_searched_group_drops_a_chosen_type_the_read_no_longer_offers() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    edit(
        &mut model,
        Intent::ChooseType {
            id: Some("1".to_owned()),
        },
    );
    edit(&mut model, export());

    let cmds = read_with(&mut model, read, &[("2", "Story")]);

    let at = asked_page(&cmds);
    assert!(at.jql.contains("issuetype in (2)"), "{}", at.jql);
}

#[test]
fn a_filter_search_that_ends_unanswered_after_the_read_landed_leaves_the_group_its_re_read() {
    for ending in ["unreachable", "refused"] {
        let mut model = cut_off();
        let read = refreshing(&mut model);
        let searched = asked_page(&edit(&mut model, export()));
        issues_opened(&mut model, "A", read);

        let error = if ending == "refused" {
            refused()
        } else {
            JiraError::Unreachable
        };
        let cmds = answer(&mut model, &searched, Err(error));

        let expected = (ending == "unreachable").then(|| "export".to_owned());
        assert_eq!(asked_page(&cmds).text, expected, "{ending}");
    }
}

#[test]
fn a_refresh_pressed_after_a_refused_filter_re_reads_the_shown_list() {
    let mut model = cut_off();
    let searched = edit(&mut model, export());
    answer(
        &mut model,
        &asked_page(&searched),
        Err(JiraError::status(400, vec!["Bad query.".to_owned()])),
    );
    let read = refreshing(&mut model);

    let cmds = issues_opened(&mut model, "A", read);

    assert_eq!(asked_page(&cmds).text, None);
}

#[test]
fn a_search_sent_before_the_refresh_that_answers_after_the_read_is_followed_by_the_re_read() {
    for pages in [1, 2] {
        let mut model = cut_off();
        let searched = edit(&mut model, export());
        let read = refreshing(&mut model);
        issues_opened(&mut model, "A", read);
        let mut at = asked_page(&searched);
        if pages == 2 {
            let first = vec![summarised("A-12", "Export")];
            let next = land(&mut model, &at, first, Some("more"));
            at = asked_page(&next);
        }

        let cmds = land(&mut model, &at, vec![summarised("A-13", "Export")], None);

        assert_eq!(asked_page(&cmds).text.as_deref(), Some("export"), "{pages}");
        assert_eq!(asked_page(&cmds).token, None, "{pages}");
    }
}

#[test]
fn a_refusal_over_an_empty_jira_answer_still_re_reads_it() {
    let mut model = cut_off();
    let searched = edit(&mut model, zzz());
    land(&mut model, &asked_page(&searched), Vec::new(), None);
    let read = refreshing(&mut model);
    refuse(&mut model, export());

    let cmds = issues_opened(&mut model, "A", read);

    assert_eq!(asked_page(&cmds).text.as_deref(), Some("zzz"));
}

#[test]
fn a_stopped_filter_stays_unsent_when_the_read_brings_back_other_types() {
    let mut model = cut_off();
    let read = refreshing(&mut model);
    typed_and_throttled(&mut model, 5);
    send(&mut model, Intent::StopThrottle);

    let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Story")]);

    let at = asked_page(&cmds);
    assert_eq!(at.text, None);
    assert!(at.jql.contains("issuetype in (1, 2)"), "{}", at.jql);
}

#[test]
fn a_held_jira_answer_is_re_read_under_the_types_the_read_brings_back() {
    let mut model = cut_off();
    let searched = edit(
        &mut model,
        Intent::SetFilterText {
            text: "zzz".to_owned(),
        },
    );
    land(
        &mut model,
        &asked_page(&searched),
        vec![summarised("A-12", "zzz")],
        None,
    );
    let read = refreshing(&mut model);
    typed_and_throttled(&mut model, 5);
    send(&mut model, Intent::StopThrottle);

    let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Story")]);

    let at = asked_page(&cmds);
    assert_eq!(at.text.as_deref(), Some("zzz"));
    assert!(at.jql.contains("issuetype in (1, 2)"), "{}", at.jql);
}

fn zzz() -> Intent {
    Intent::SetFilterText {
        text: "zzz".to_owned(),
    }
}

fn refused() -> JiraError {
    JiraError::status(400, vec!["Bad query.".to_owned()])
}

fn refuse(model: &mut AppModel, intent: Intent) {
    let searched = edit(model, intent);
    answer(model, &asked_page(&searched), Err(refused()));
}

fn first_run_with_a_page() -> (AppModel, ListAsk) {
    let mut model = model();
    let cmds = opened_cmds(&mut model);
    let progress_at = asked(&cmds, GroupKind::InProgress).unwrap();
    land(&mut model, &progress_at, progress_rows(&["A-1"]), None);
    let first = vec![labelled("A-10", "ui")];
    let next = land(&mut model, &asked_page(&cmds), first, Some("t1"));
    (model, asked_page(&next))
}

#[test]
fn a_re_read_that_answers_before_the_next_read_lands_does_not_serve_that_refresh() {
    let mut model = cut_off();
    let first = refreshing(&mut model);
    let re_read = asked_page(&issues_opened(&mut model, "A", first));
    let second = refreshing(&mut model);
    land(&mut model, &re_read, vec![labelled("A-12", "ui")], None);

    let cmds = issues_opened(&mut model, "A", second);

    assert_eq!(asked_page(&cmds).token, None);
}

#[test]
fn a_re_read_still_out_when_the_next_read_lands_serves_that_refresh_too() {
    let mut model = cut_off();
    let first = refreshing(&mut model);
    let re_read = asked_page(&issues_opened(&mut model, "A", first));
    let second = refreshing(&mut model);

    let at_the_read = issues_opened(&mut model, "A", second);
    let landed = land(&mut model, &re_read, vec![labelled("A-12", "ui")], None);

    assert!(asked(&at_the_read, GroupKind::ToDo).is_none());
    assert!(asked(&landed, GroupKind::ToDo).is_none());
}

#[test]
fn a_first_run_out_at_a_refresh_is_read_again_when_it_ends() {
    for fails in [false, true] {
        let (mut model, next) = first_run_with_a_page();
        let read = refreshing(&mut model);
        let at_the_read = issues_opened(&mut model, "A", read);
        assert!(asked(&at_the_read, GroupKind::ToDo).is_none(), "{fails}");

        let result = if fails {
            Err(JiraError::Unreachable)
        } else {
            Ok((vec![labelled("A-11", "api")], None))
        };
        let cmds = answer(&mut model, &next, result);

        assert_eq!(asked_page(&cmds).token, None, "{fails}");
    }
}

#[test]
fn a_done_group_first_run_out_at_a_refresh_is_read_again_when_it_ends() {
    let mut model = whole();
    let shown = send(&mut model, Intent::ToggleShowDone);
    let first = asked(&shown, GroupKind::Done).unwrap();
    let read = refreshing(&mut model);
    issues_opened(&mut model, "A", read);

    let cmds = land(&mut model, &first, vec![row("A-30", "Done")], None);

    assert!(asked(&cmds, GroupKind::Done).is_some());
}

#[test]
fn a_filtered_answer_halted_after_a_refresh_is_read_again() {
    let mut model = cut_off();
    let searched = edit(&mut model, export());
    let first = vec![summarised("A-12", "Export")];
    land(&mut model, &asked_page(&searched), first, Some("t1"));
    let read = refreshing(&mut model);
    issues_opened(&mut model, "A", read);
    send(&mut model, zzz());

    let cmds = edit(&mut model, export());

    assert_eq!(asked_page(&cmds).text.as_deref(), Some("export"));
    assert_eq!(asked_page(&cmds).token, None);
}

#[test]
fn a_refused_in_progress_search_is_not_sent_again_by_the_refresh() {
    for read_first in [false, true] {
        let (mut model, ..) = both_cut_off();
        let read = refreshing(&mut model);
        let searched = edit(&mut model, export());
        let progress = asked(&searched, GroupKind::InProgress).unwrap();
        let mut cmds = Vec::new();
        if read_first {
            cmds.extend(issues_opened(&mut model, "A", read));
        }
        cmds.extend(answer(&mut model, &progress, Err(refused())));
        if !read_first {
            cmds.extend(issues_opened(&mut model, "A", read));
        }

        let again = asked(&cmds, GroupKind::InProgress).unwrap();
        assert_eq!(again.text, None, "{read_first}");
    }
}

#[test]
fn stop_sends_nothing_for_a_stopped_group_that_owes_a_refresh() {
    for read_first in [false, true] {
        let mut model = cut_off();
        let read = refreshing(&mut model);
        typed_and_throttled(&mut model, 5);
        if read_first {
            issues_opened(&mut model, "A", read);
        }

        let mut cmds = send(&mut model, Intent::StopThrottle);
        if !read_first {
            cmds.extend(issues_opened(&mut model, "A", read));
        }

        assert!(asked(&cmds, GroupKind::ToDo).is_none(), "{read_first}");
    }
}

#[test]
fn a_held_filter_with_the_only_type_chosen_stays_unsent_when_a_type_is_added() {
    for stopped in [false, true] {
        let mut model = cut_off();
        edit(
            &mut model,
            Intent::ChooseType {
                id: Some("1".to_owned()),
            },
        );
        let read = refreshing(&mut model);
        if stopped {
            typed_and_throttled(&mut model, 5);
            send(&mut model, Intent::StopThrottle);
        } else {
            refuse(&mut model, export());
        }

        let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Story")]);

        assert_eq!(asked_page(&cmds).text, None, "{stopped}");
    }
}

#[test]
fn dropping_the_added_type_with_text_typed_asks_jira_nothing() {
    let mut model = whole();
    let read = refreshing(&mut model);
    let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Bug")]);
    answer(&mut model, &asked_page(&cmds), Err(JiraError::Unreachable));
    edit(
        &mut model,
        Intent::SetFilterText {
            text: "A-11".to_owned(),
        },
    );
    send(
        &mut model,
        Intent::ChooseType {
            id: Some("2".to_owned()),
        },
    );

    let cmds = edit(&mut model, Intent::ChooseType { id: None });

    assert!(asked(&cmds, GroupKind::ToDo).is_none_or(|at| at.text.is_none()));
    assert_eq!(to_do_keys(&model), ["A-11"]);
    assert!(!group(&model, GroupKind::ToDo).unwrap().dimmed);
}

#[test]
fn a_whole_group_filters_on_screen_again_once_the_added_type_is_dropped() {
    for searched in [false, true] {
        let mut model = whole();
        let read = refreshing(&mut model);
        let cmds = read_with(&mut model, read, &[("1", "Task"), ("2", "Bug")]);
        answer(&mut model, &asked_page(&cmds), Err(JiraError::Unreachable));
        let bug = Intent::ChooseType {
            id: Some("2".to_owned()),
        };
        if searched {
            refuse(&mut model, bug);
        } else {
            send(&mut model, bug);
        }
        edit(&mut model, Intent::ChooseType { id: None });

        let cmds = edit(
            &mut model,
            Intent::SetFilterText {
                text: "A-11".to_owned(),
            },
        );

        assert!(asked(&cmds, GroupKind::ToDo).is_none(), "{searched}");
        assert_eq!(to_do_keys(&model), ["A-11"], "{searched}");
    }
}

const TWO_TYPES: [(&str, &str); 2] = [("1", "Task"), ("2", "Story")];

fn throttle(model: &mut AppModel, at: &ListAsk) {
    model.update(Msg::ListThrottled {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Issues(at.kind),
        generation: at.generation,
        seconds: 5,
    });
}

#[test]
fn a_done_group_first_opened_with_a_type_chosen_keeps_it_in_the_re_read() {
    for stopped in [false, true] {
        let mut model = model();
        let cmds = read_with(&mut model, 1, &TWO_TYPES);
        let mut model = cut_off_from(model, &cmds);
        let chosen = Intent::ChooseType {
            id: Some("1".to_owned()),
        };
        edit(&mut model, chosen);
        let shown = send(&mut model, Intent::ToggleShowDone);
        let first = asked(&shown, GroupKind::Done).unwrap();
        land(&mut model, &first, vec![row("A-30", "Done")], None);
        let read = refreshing(&mut model);
        let searched = edit(&mut model, export());
        let done = asked(&searched, GroupKind::Done).unwrap();
        let mut types = TWO_TYPES.to_vec();
        if stopped {
            throttle(&mut model, &done);
            send(&mut model, Intent::StopThrottle);
            types.push(("3", "Bug"));
        } else {
            answer(&mut model, &done, Err(refused()));
        }

        let cmds = read_with(&mut model, read, &types);

        let again = asked(&cmds, GroupKind::Done).unwrap();
        assert_eq!(again.text, None, "{stopped}");
        assert!(again.jql.contains("issuetype in (1) "), "{}", again.jql);
    }
}

fn back_to_issues(model: &mut AppModel) -> u64 {
    for view in [ViewKind::Epics, ViewKind::Issues] {
        send(model, Intent::ShowView { view });
    }
    load_generation(model)
}

#[test]
fn stop_keeps_a_return_visits_re_read_for_when_the_project_read_lands() {
    for order in ["typed", "left waiting", "read retried"] {
        let mut model = cut_off();
        if order == "left waiting" {
            typed_and_throttled(&mut model, 5);
        }
        let mut read = back_to_issues(&mut model);
        if order == "read retried" {
            model.update(Msg::IssuesOpened {
                epoch: model.epoch,
                project: "A".to_owned(),
                generation: read,
                result: Err(JiraError::Unreachable),
            });
            read = refreshing(&mut model);
        }
        if order != "left waiting" {
            typed_and_throttled(&mut model, 5);
        }

        let stopped = send(&mut model, Intent::StopThrottle);
        let cmds = issues_opened(&mut model, "A", read);

        assert!(asked(&stopped, GroupKind::ToDo).is_none(), "{order}");
        let again = asked_page(&cmds);
        assert_eq!((again.text, again.token), (None, None), "{order}");
    }
}

#[test]
fn stop_ends_a_refreshs_re_read_once_the_return_visit_was_read() {
    let mut model = cut_off();
    let visit = back_to_issues(&mut model);
    let re_read = issues_opened(&mut model, "A", visit);
    let rows = vec![row("A-10", "To Do")];
    end_with_a_token(&mut model, asked_page(&re_read), rows);
    let read = refreshing(&mut model);
    typed_and_throttled(&mut model, 5);
    send(&mut model, Intent::StopThrottle);

    let cmds = issues_opened(&mut model, "A", read);

    assert!(asked(&cmds, GroupKind::ToDo).is_none());
}
