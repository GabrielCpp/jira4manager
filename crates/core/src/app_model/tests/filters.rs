use std::collections::HashMap;

use jira_api::{IssueRow, IssueType};

use super::IssuesPage;
use super::{
    Shown, banner, flow, groups, highlight_next, highlighted, keys, kind, model, row, select,
    settled, shown, toggle, toggle_done, toolbar,
};
use crate::app_model::{AppModel, Cmd, Msg, Opened};
use crate::copy;
use crate::snapshot::{GroupFoot, Intent};

fn typed(key: &str, summary: &str, status: &str, type_id: &str, type_name: &str) -> IssueRow {
    let mut issue = row(key, status);
    issue.fields.summary = summary.to_string();
    issue.fields.issuetype = Some(IssueType {
        id: type_id.to_string(),
        name: type_name.to_string(),
        hierarchy_level: Some(0),
        subtask: false,
    });
    issue
}

fn bug(key: &str, summary: &str, status: &str) -> IssueRow {
    typed(key, summary, status, "2", "Bug")
}

fn task(key: &str, summary: &str, status: &str) -> IssueRow {
    typed(key, summary, status, "1", "Task")
}

fn offered() -> Vec<IssueType> {
    vec![kind("1", "Task"), kind("2", "Bug"), kind("3", "Story")]
}

fn answered_with(
    model: &mut AppModel,
    generation: u64,
    types: Option<Vec<IssueType>>,
    page: IssuesPage,
) -> Vec<Cmd> {
    let rows = page.rows;
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation,
        result: Ok(Opened {
            statuses: flow(),
            types,
            epics: HashMap::new(),
            epic_types: Some(Vec::new()),
        }),
    });
    super::echo_groups(model, cmds, &rows)
}

fn open(rows: Vec<IssueRow>) -> AppModel {
    let mut model = model();
    answered_with(&mut model, 1, Some(offered()), IssuesPage { rows });
    model
}

fn lineup() -> AppModel {
    open(vec![
        task("A-1", "Login fails", "To Do"),
        bug("A-2", "Export", "In Progress"),
        task("A-12", "Case study", "To Do"),
        bug("A-3", "Login page crash", "To Do"),
    ])
}

fn choose(model: &mut AppModel, id: Option<&str>) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::ChooseType {
        id: id.map(str::to_string),
    }))
}

fn type_text(model: &mut AppModel, text: &str) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::SetFilterText {
        text: text.to_string(),
    }))
}

fn clear(model: &mut AppModel) -> Vec<Cmd> {
    model.update(Msg::Intent(Intent::ClearFilters))
}

fn sorted(model: &AppModel) -> Vec<String> {
    let mut found = keys(model);
    found.sort();
    found
}

fn selected_chips(model: &AppModel) -> Vec<String> {
    toolbar(model)
        .filters
        .types
        .into_iter()
        .filter(|chip| chip.selected)
        .map(|chip| chip.name)
        .collect()
}

fn no_match(model: &AppModel) -> (String, Option<String>) {
    match shown(model).1 {
        Shown::NoMatch { line, banner, .. } => (line, banner),
        other => panic!("expected the filtered-empty state, got {other:?}"),
    }
}

#[test]
fn the_bar_offers_all_types_then_each_standard_type_in_jira_order() {
    let model = lineup();

    let names: Vec<String> = toolbar(&model)
        .filters
        .types
        .into_iter()
        .map(|chip| chip.name)
        .collect();

    assert_eq!(names, [copy::ALL_TYPES, "Task", "Bug", "Story"]);
    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
    let letters: Vec<String> = toolbar(&model)
        .filters
        .types
        .into_iter()
        .map(|chip| chip.letter)
        .collect();
    assert_eq!(letters, ["A", "T", "B", "S"]);
}

#[test]
fn the_chip_letters_are_the_first_character_of_each_type_name_upper_cased() {
    let mut model = model();
    answered_with(
        &mut model,
        1,
        Some(vec![
            kind("1", "Bug"),
            kind("2", "incident"),
            kind("3", "2nd line"),
        ]),
        IssuesPage { rows: Vec::new() },
    );

    let chips = toolbar(&model).filters.types;

    let names: Vec<&str> = chips.iter().map(|chip| chip.name.as_str()).collect();
    assert_eq!(names, [copy::ALL_TYPES, "Bug", "incident", "2nd line"]);
    let letters: Vec<&str> = chips.iter().map(|chip| chip.letter.as_str()).collect();
    assert_eq!(letters, ["A", "B", "I", "2"]);
}

#[test]
fn choosing_a_type_narrows_the_list_and_the_count_and_sends_nothing() {
    let mut model = lineup();

    let cmds = choose(&mut model, Some("2"));

    assert!(cmds.is_empty());
    assert_eq!(sorted(&model), ["A-2", "A-3"]);
    assert_eq!(selected_chips(&model), ["Bug"]);
    assert_eq!(toolbar(&model).count, Some(copy::issue_count(2)));
}

#[test]
fn choosing_the_selected_type_again_changes_nothing() {
    let mut model = lineup();
    choose(&mut model, Some("2"));
    let before = (keys(&model), toolbar(&model));

    let cmds = choose(&mut model, Some("2"));

    assert!(cmds.is_empty());
    assert_eq!((keys(&model), toolbar(&model)), before);
}

#[test]
fn another_type_replaces_the_first_and_all_types_removes_it() {
    let mut model = lineup();
    choose(&mut model, Some("2"));

    choose(&mut model, Some("1"));
    assert_eq!(sorted(&model), ["A-1", "A-12"]);
    assert_eq!(selected_chips(&model), ["Task"]);

    choose(&mut model, None);
    assert_eq!(sorted(&model), ["A-1", "A-12", "A-2", "A-3"]);
    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
}

#[test]
fn a_type_nobody_offered_is_not_chosen() {
    let mut model = lineup();

    choose(&mut model, Some("77"));

    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
    assert_eq!(keys(&model).len(), 4);
}

#[test]
fn a_type_with_no_loaded_issue_is_still_offered_and_chosen_to_an_empty_result() {
    let mut model = lineup();

    choose(&mut model, Some("3"));

    assert_eq!(selected_chips(&model), ["Story"]);
    let (line, ..) = no_match(&model);
    assert_eq!(line, copy::NO_MATCH);
}

#[test]
fn the_text_matches_the_key_and_the_summary_ignoring_case_and_outer_blanks() {
    let mut model = lineup();

    for text in ["a-1", "A-1", "  a-1  "] {
        type_text(&mut model, text);
        assert_eq!(sorted(&model), ["A-1", "A-12"], "text {text:?}");
    }
    type_text(&mut model, "login");
    assert_eq!(sorted(&model), ["A-1", "A-3"]);
    type_text(&mut model, "study");
    assert_eq!(keys(&model), ["A-12"]);
}

#[test]
fn blank_only_text_filters_nothing_and_the_box_keeps_the_blanks() {
    let mut model = lineup();

    type_text(&mut model, "   ");

    assert_eq!(keys(&model).len(), 4);
    let bar = toolbar(&model).filters;
    assert_eq!(bar.text, "   ");
    assert!(bar.clear.is_none());
}

#[test]
fn pasted_newlines_become_blanks_and_case_folds_by_unicode() {
    let mut model = open(vec![
        task("A-1", "Été", "To Do"),
        task("A-2", "login fails", "To Do"),
    ]);

    type_text(&mut model, "login\nfails");
    assert_eq!(toolbar(&model).filters.text, "login fails");
    assert_eq!(keys(&model), ["A-2"]);

    type_text(&mut model, "ÉTÉ");
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn type_and_text_combine_with_and_and_empty_groups_vanish() {
    let mut model = lineup();

    choose(&mut model, Some("2"));
    type_text(&mut model, "login");

    assert_eq!(keys(&model), ["A-3"]);
    let names: Vec<String> = groups(&model)
        .into_iter()
        .map(|group| group.head.name)
        .collect();
    assert_eq!(names, [copy::TODO_GROUP]);
}

#[test]
fn the_count_reads_the_issues_in_scope_that_pass_the_filters() {
    let mut model = lineup();

    type_text(&mut model, "login");
    assert_eq!(toolbar(&model).count, Some("2 issues".to_string()));
    type_text(&mut model, "export");
    assert_eq!(toolbar(&model).count, Some("1 issue".to_string()));
    type_text(&mut model, "nothing like it");
    assert_eq!(toolbar(&model).count, Some("0 issues".to_string()));
}

#[test]
fn clear_filters_shows_only_while_a_filter_is_active() {
    let mut model = lineup();
    assert!(toolbar(&model).filters.clear.is_none());

    choose(&mut model, Some("2"));
    assert!(toolbar(&model).filters.clear.is_some());

    choose(&mut model, None);
    type_text(&mut model, "x");
    assert!(toolbar(&model).filters.clear.is_some());

    type_text(&mut model, "");
    assert!(toolbar(&model).filters.clear.is_none());
}

#[test]
fn clearing_restores_every_issue_empties_the_box_and_keeps_show_done() {
    let mut model = settled(&["A-1", "A-2"]);
    toggle_done(
        &mut model,
        IssuesPage {
            rows: vec![task("A-9", "Old", "Done")],
        },
    );
    choose(&mut model, Some("1"));
    type_text(&mut model, "summary of a-1");
    let revision = toolbar(&model).filters.text_revision;

    let cmds = clear(&mut model);

    assert!(cmds.is_empty());
    let bar = toolbar(&model).filters;
    assert_eq!(bar.text, "");
    assert!(bar.text_revision > revision);
    assert!(bar.clear.is_none());
    assert_eq!(sorted(&model), ["A-1", "A-2", "A-9"]);
    assert!(toolbar(&model).show_done.on);
}

#[test]
fn an_empty_project_shows_the_empty_message_whatever_the_filters() {
    let mut model = open(Vec::new());

    choose(&mut model, Some("2"));

    assert!(matches!(shown(&model).1, Shown::Empty { .. }));
    assert!(toolbar(&model).filters.clear.is_some());
}

#[test]
fn done_issues_that_show_done_hides_are_not_in_scope() {
    let mut model = open(Vec::new());
    toggle_done(
        &mut model,
        IssuesPage {
            rows: vec![bug("A-9", "Old crash", "Done")],
        },
    );
    choose(&mut model, Some("2"));
    assert_eq!(keys(&model), ["A-9"]);

    toggle(&mut model);

    assert!(matches!(shown(&model).1, Shown::Empty { .. }));
    assert!(toolbar(&model).filters.clear.is_some());
}

#[test]
fn a_filter_with_every_page_loaded_shows_the_final_line() {
    let mut model = lineup();

    type_text(&mut model, "zzz");

    let (line, banner) = no_match(&model);
    assert_eq!(line, copy::NO_MATCH);
    assert!(banner.is_none());
    assert_eq!(toolbar(&model).count, Some("0 issues".to_string()));
}

#[test]
fn a_filter_that_hides_every_row_while_the_done_page_runs_shows_only_the_done_loading_line() {
    let mut model = lineup();
    toggle(&mut model);

    type_text(&mut model, "zzz");

    let shown_groups = groups(&model);
    assert_eq!(shown_groups.len(), 1);
    assert_eq!(shown_groups[0].head.name, copy::DONE_GROUP);
    assert_eq!(shown_groups[0].foot, Some(GroupFoot::Loading));
    assert_eq!(shown_groups[0].rows, Vec::new());
}

#[test]
fn clearing_from_the_filtered_empty_state_brings_every_issue_back() {
    let mut model = lineup();
    type_text(&mut model, "zzz");

    clear(&mut model);

    assert_eq!(keys(&model).len(), 4);
    assert!(toolbar(&model).filters.clear.is_none());
}

#[test]
fn a_project_switch_clears_the_filters_and_the_same_project_keeps_them() {
    let mut model = lineup();
    choose(&mut model, Some("2"));
    type_text(&mut model, "login");
    let before = toolbar(&model).filters;

    let cmds = model.update(Msg::Intent(Intent::SelectProject {
        key: "A".to_string(),
    }));
    assert!(cmds.is_empty());
    assert_eq!(toolbar(&model).filters, before);

    select(&mut model, "B");
    select(&mut model, "A");
    let bar = toolbar(&model).filters;
    assert_eq!(bar.text, "");
    assert!(bar.clear.is_none());
    assert!(
        bar.types
            .iter()
            .all(|chip| chip.selected == chip.id.is_none())
    );
}

#[test]
fn filters_do_nothing_under_the_skeleton_and_the_load_error() {
    let mut model = model();
    choose(&mut model, Some("2"));
    type_text(&mut model, "x");
    let bar = toolbar(&model).filters;
    assert!(!bar.enabled);
    assert_eq!(bar.text, "");
    assert!(bar.clear.is_none());

    super::refuse(&mut model, "A", 1);
    type_text(&mut model, "x");
    assert!(!toolbar(&model).filters.enabled);
    assert_eq!(toolbar(&model).filters.text, "");
}

#[test]
fn a_refresh_that_drops_the_chosen_type_clears_it_and_keeps_the_text() {
    let mut model = lineup();
    select(&mut model, "B");
    select(&mut model, "A");
    choose(&mut model, Some("2"));
    type_text(&mut model, "login");

    let generation = super::load_generation(&model);

    answered_with(
        &mut model,
        generation,
        Some(vec![kind("1", "Task")]),
        IssuesPage {
            rows: vec![task("A-1", "Login fails", "To Do")],
        },
    );

    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
    assert_eq!(toolbar(&model).filters.text, "login");
    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_refresh_that_still_offers_the_chosen_type_keeps_both_filters() {
    let mut model = lineup();
    select(&mut model, "B");
    select(&mut model, "A");
    choose(&mut model, Some("2"));
    type_text(&mut model, "login");
    assert_eq!(keys(&model), ["A-3"]);

    let generation = super::load_generation(&model);

    answered_with(
        &mut model,
        generation,
        Some(offered()),
        IssuesPage {
            rows: vec![
                task("A-1", "Login fails", "To Do"),
                bug("A-2", "Export", "In Progress"),
                task("A-12", "Case study", "To Do"),
                bug("A-3", "Login page crash", "To Do"),
            ],
        },
    );

    assert_eq!(selected_chips(&model), ["Bug"]);
    assert_eq!(toolbar(&model).filters.text, "login");
    assert_eq!(keys(&model), ["A-3"]);
}

#[test]
fn a_failed_types_read_offers_all_types_only_and_still_lists_the_issues() {
    let mut model = model();

    answered_with(
        &mut model,
        1,
        None,
        IssuesPage {
            rows: vec![task("A-1", "Login fails", "To Do")],
        },
    );

    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
    assert_eq!(toolbar(&model).filters.types.len(), 1);
    assert_eq!(keys(&model), ["A-1"]);
    choose(&mut model, Some("1"));
    assert_eq!(selected_chips(&model), [copy::ALL_TYPES]);
}

#[test]
fn an_answer_with_no_standard_type_offers_all_types_only_and_shows_the_empty_project() {
    let mut model = model();

    answered_with(
        &mut model,
        1,
        Some(Vec::new()),
        IssuesPage { rows: Vec::new() },
    );

    assert_eq!(toolbar(&model).filters.types.len(), 1);
    assert!(matches!(shown(&model).1, Shown::Empty { .. }));
}

#[test]
fn a_row_of_a_type_with_no_chip_shows_under_all_types_only() {
    let mut model = open(vec![
        task("A-1", "Login", "To Do"),
        typed("A-2", "Odd one", "To Do", "55", "Incident"),
    ]);
    assert_eq!(sorted(&model), ["A-1", "A-2"]);

    choose(&mut model, Some("1"));

    assert_eq!(keys(&model), ["A-1"]);
}

#[test]
fn a_highlighted_row_a_filter_hides_gives_up_the_highlight() {
    let mut model = lineup();
    highlight_next(&mut model);
    assert_eq!(highlighted(&model), ["A-2"]);

    choose(&mut model, Some("1"));

    let marked = highlighted(&model);
    assert!(marked.iter().all(|key| keys(&model).contains(key)));
    let cmds = model.update(Msg::Intent(Intent::OpenHighlighted));
    for cmd in cmds {
        if let Cmd::ReadIssue { key, .. } = cmd {
            assert!(keys(&model).contains(&key), "opened hidden {key}");
        }
    }
}

#[test]
fn the_done_read_goes_without_the_filters_and_narrows_the_done_issues() {
    let mut model = lineup();
    choose(&mut model, Some("2"));

    let cmds = toggle(&mut model);
    assert_eq!(super::done_page(&cmds).unwrap().0.type_ids, ["1", "2", "3"]);
    super::echo_groups(
        &mut model,
        cmds,
        &IssuesPage {
            rows: vec![
                bug("A-8", "Old crash", "Done"),
                task("A-9", "Old chore", "Done"),
            ],
        }
        .rows,
    );

    assert_eq!(sorted(&model), ["A-2", "A-3", "A-8"]);
    assert_eq!(selected_chips(&model), ["Bug"]);
    assert_eq!(banner(&model), None);
}
