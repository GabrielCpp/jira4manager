use std::collections::HashMap;

use jira_api::{
    IssueRow, IssueType, Myself, ParentFields, ParentRef, Priority, Status, StatusCategory,
};

use super::IssuesPage;
use super::{
    Shown, answered_cut, banner, flow, groups, keys, kind, later_page, model, refuse, row, select,
    send, toggle_done, toolbar,
};
use crate::app_model::{AppModel, Cmd, Msg, Opened};
use crate::copy;
use crate::snapshot::{EpicGroup, Intent, LabelMode, Pill, PillFooter, PillList, PillView};

const PEOPLE: [(&str, &str); 3] = [
    ("acc-dana-111111", "Dana Lee"),
    ("acc-dana-222222", "Dana Lee"),
    ("acc-omar-333333", "Omar Haddad"),
];

fn labelled(mut row: IssueRow, labels: &[&str]) -> IssueRow {
    row.fields.labels = labels.iter().map(|label| (*label).to_string()).collect();
    row
}

fn bugged(mut row: IssueRow) -> IssueRow {
    row.fields.issuetype = Some(IssueType {
        id: "2".to_string(),
        name: "Bug".to_string(),
        hierarchy_level: Some(0),
        subtask: false,
    });
    row
}

fn owned(mut row: IssueRow, account_id: &str, name: &str) -> IssueRow {
    row.fields.assignee = Some(Myself {
        account_id: account_id.to_string(),
        display_name: name.to_string(),
    });
    row
}

fn rated(mut row: IssueRow, id: &str, name: &str) -> IssueRow {
    row.fields.priority = Some(Priority {
        id: id.to_string(),
        name: name.to_string(),
    });
    row
}

pub(super) fn under(mut row: IssueRow, key: &str, summary: Option<&str>) -> IssueRow {
    row.fields.parent = Some(ParentRef {
        key: key.to_string(),
        fields: summary.map(|summary| ParentFields {
            summary: summary.to_string(),
            status: None,
            issuetype: None,
        }),
    });
    row
}

fn in_progress(key: &str, status_name: &str) -> IssueRow {
    let mut issue = row(key, status_name);
    issue.fields.status.status_category = Some(StatusCategory {
        key: "indeterminate".to_string(),
    });
    issue
}

fn mix_rows() -> Vec<IssueRow> {
    vec![
        under(
            owned(
                rated(
                    labelled(row("A-1", "To Do"), &["backend", "urgent"]),
                    "2",
                    "High",
                ),
                PEOPLE[0].0,
                PEOPLE[0].1,
            ),
            "A-100",
            Some("Alpha launch"),
        ),
        under(
            owned(
                rated(
                    labelled(row("A-2", "In Progress"), &["backend"]),
                    "3",
                    "Medium",
                ),
                PEOPLE[1].0,
                PEOPLE[1].1,
            ),
            "A-101",
            None,
        ),
        row("A-3", "To Do"),
        owned(
            rated(labelled(row("A-4", "In Progress"), &["urgent"]), "4", "Low"),
            PEOPLE[2].0,
            PEOPLE[2].1,
        ),
    ]
}

fn answer_rows(model: &mut AppModel, generation: u64, rows: Vec<IssueRow>) -> Vec<Cmd> {
    answer_page(model, generation, IssuesPage { rows })
}

fn answer_page(model: &mut AppModel, generation: u64, page: IssuesPage) -> Vec<Cmd> {
    let rows = page.rows;
    let cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation,
        result: Ok(Opened {
            statuses: flow(),
            types: Some(vec![kind("1", "Task")]),
            epics: HashMap::new(),
            epic_types: Some(Vec::new()),
        }),
    });
    super::echo_groups(model, cmds, &rows)
}

pub(super) fn open(rows: Vec<IssueRow>) -> AppModel {
    let mut model = model();
    answer_rows(&mut model, 1, rows);
    model
}

fn mix() -> AppModel {
    open(mix_rows())
}

fn pill(model: &AppModel, which: Pill) -> PillView {
    toolbar(model)
        .filters
        .pills
        .into_iter()
        .find(|view| view.pill == which)
        .unwrap()
}

fn texts(model: &AppModel, which: Pill) -> Vec<String> {
    pill(model, which)
        .list
        .unwrap()
        .values
        .into_iter()
        .map(|value| value.text)
        .collect()
}

fn open_list(model: &mut AppModel, which: Pill) {
    if !pill(model, which).open {
        send(model, Intent::TogglePill { pill: which });
    }
}

pub(super) fn tick(model: &mut AppModel, which: Pill, text: &str) -> Vec<Cmd> {
    open_list(model, which);
    let token = pill(model, which)
        .list
        .unwrap()
        .values
        .into_iter()
        .find(|value| value.text == text)
        .unwrap_or_else(|| panic!("no value {text:?} in the {which:?} list"))
        .token;
    send(model, Intent::ToggleValue { pill: which, token })
}

pub(super) fn ticked(model: &AppModel, which: Pill) -> Vec<String> {
    pill(model, which)
        .list
        .unwrap()
        .values
        .into_iter()
        .filter(|value| value.ticked)
        .map(|value| value.text)
        .collect()
}

fn sorted(model: &AppModel) -> Vec<String> {
    let mut found = keys(model);
    found.sort();
    found
}

fn jql(model: &AppModel) -> String {
    toolbar(model).filters.jql.unwrap()
}

fn value_text(model: &AppModel, which: Pill) -> Option<String> {
    pill(model, which).value_text
}

#[test]
fn five_pills_follow_the_type_controls_with_bare_names() {
    let model = mix();

    let bar = toolbar(&model).filters;

    let names: Vec<&str> = bar.pills.iter().map(|view| view.name.as_str()).collect();
    assert_eq!(names, ["Epic", "Label", "Assignee", "Priority", "Status"]);
    for view in &bar.pills {
        assert_eq!(view.label, view.name);
        assert_eq!(view.value_text, None);
        assert!(view.enabled && !view.applied && !view.open);
        assert_eq!(view.list, None);
    }
}

#[test]
fn a_pill_toggles_its_list_and_only_one_list_shows_at_a_time() {
    let mut model = mix();

    send(&mut model, Intent::TogglePill { pill: Pill::Epic });
    assert!(pill(&model, Pill::Epic).open);
    send(&mut model, Intent::TogglePill { pill: Pill::Epic });
    assert!(!pill(&model, Pill::Epic).open);
    send(&mut model, Intent::TogglePill { pill: Pill::Epic });
    send(&mut model, Intent::TogglePill { pill: Pill::Label });

    let open: Vec<Pill> = toolbar(&model)
        .filters
        .pills
        .iter()
        .filter(|view| view.open)
        .map(|view| view.pill)
        .collect();
    assert_eq!(open, [Pill::Label]);
    assert_eq!(pill(&model, Pill::Epic).list, None);
}

#[test]
fn each_list_offers_the_values_of_the_issues_in_scope() {
    let mut model = mix();

    open_list(&mut model, Pill::Epic);
    assert_eq!(
        texts(&model, Pill::Epic),
        ["No epic", "A-101", "A-100 Alpha launch"]
    );
    open_list(&mut model, Pill::Label);
    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "backend", "urgent"]
    );
    open_list(&mut model, Pill::Assignee);
    assert_eq!(
        texts(&model, Pill::Assignee),
        [
            "Unassigned".to_string(),
            "Dana Lee (…111111)".to_string(),
            "Dana Lee (…222222)".to_string(),
            "Omar Haddad".to_string(),
        ]
    );
    open_list(&mut model, Pill::Priority);
    assert_eq!(texts(&model, Pill::Priority), ["High", "Medium", "Low"]);
    open_list(&mut model, Pill::Status);
    assert_eq!(texts(&model, Pill::Status), ["In Progress", "To Do"]);
}

#[test]
fn an_account_id_shorter_than_six_characters_shows_whole_in_the_cue() {
    let mut model = open(vec![
        owned(row("A-1", "To Do"), "ab12", "Sam Ng"),
        owned(row("A-2", "To Do"), "acc-sam-999999", "Sam Ng"),
        owned(row("A-3", "To Do"), "acc-sam-555555", "sam ng"),
    ]);

    open_list(&mut model, Pill::Assignee);

    assert_eq!(
        texts(&model, Pill::Assignee),
        [
            "Unassigned".to_string(),
            "Sam Ng (…ab12)".to_string(),
            "sam ng".to_string(),
            "Sam Ng (…999999)".to_string(),
        ]
    );
}

#[test]
fn values_sort_per_pill_and_show_done_never_reorders_priority() {
    let mut model = open(vec![
        under(
            rated(
                labelled(row("A-1", "To Do"), &["beta", "alpha", "Alpha"]),
                "3",
                "Medium",
            ),
            "A-10",
            Some("Same"),
        ),
        under(rated(row("A-2", "To Do"), "2", "High"), "A-9", Some("same")),
        under(in_progress("A-3", "In progress"), "A-2", Some("Zed")),
        under(row("A-4", "In Progress"), "A-5", Some("alpha")),
        owned(row("A-5", "To Do"), "acc-b", "bob"),
        owned(row("A-6", "To Do"), "acc-a", "Bob"),
        owned(row("A-7", "To Do"), "acc-c", "Alice"),
    ]);

    open_list(&mut model, Pill::Epic);
    assert_eq!(
        texts(&model, Pill::Epic),
        ["No epic", "A-5 alpha", "A-9 same", "A-10 Same", "A-2 Zed"]
    );
    open_list(&mut model, Pill::Label);
    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "Alpha", "alpha", "beta"]
    );
    open_list(&mut model, Pill::Status);
    assert_eq!(
        texts(&model, Pill::Status),
        ["In Progress", "In progress", "To Do"]
    );
    open_list(&mut model, Pill::Assignee);
    assert_eq!(
        texts(&model, Pill::Assignee),
        [
            "Unassigned".to_string(),
            "Alice".to_string(),
            "Bob".to_string(),
            "bob".to_string(),
        ]
    );

    open_list(&mut model, Pill::Priority);
    let before = texts(&model, Pill::Priority);
    assert_eq!(before, ["High", "Medium"]);
    toggle_done(
        &mut model,
        IssuesPage {
            rows: vec![rated(row("A-8", "Done"), "1", "Highest")],
        },
    );
    assert_eq!(texts(&model, Pill::Priority), ["Highest", "High", "Medium"]);
}

#[test]
fn a_ticked_person_who_left_the_issues_stays_listed_after_a_refresh() {
    let mut model = mix();
    select(&mut model, "B");
    select(&mut model, "A");
    tick(&mut model, Pill::Assignee, "Omar Haddad");

    let generation = super::load_generation(&model);

    answer_rows(&mut model, generation, vec![row("A-1", "To Do")]);

    assert_eq!(texts(&model, Pill::Assignee), ["Unassigned", "Omar Haddad"]);
    assert_eq!(ticked(&model, Pill::Assignee), ["Omar Haddad"]);
    assert_eq!(
        value_text(&model, Pill::Assignee).as_deref(),
        Some("Omar Haddad")
    );
}

#[test]
fn a_page_that_lands_while_a_list_is_open_adds_its_values() {
    let mut model = model();
    let pending = answered_cut(
        &mut model,
        "A",
        1,
        IssuesPage {
            rows: vec![labelled(row("A-1", "In Progress"), &["backend"])],
        },
        "p2",
    );
    open_list(&mut model, Pill::Label);
    assert_eq!(texts(&model, Pill::Label), ["No label", "backend"]);

    later_page(
        &mut model,
        &pending,
        IssuesPage {
            rows: vec![labelled(row("A-2", "In Progress"), &["urgent"])],
        },
    );

    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "backend", "urgent"]
    );
}

#[test]
fn ticking_a_value_filters_the_list_and_ticking_it_again_restores_it() {
    let mut model = mix();

    tick(&mut model, Pill::Priority, "High");

    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(ticked(&model, Pill::Priority), ["High"]);
    assert!(pill(&model, Pill::Priority).applied);
    tick(&mut model, Pill::Priority, "High");
    assert_eq!(sorted(&model), ["A-1", "A-2", "A-3", "A-4"]);
    assert!(!pill(&model, Pill::Priority).applied);
    assert!(pill(&model, Pill::Priority).open);
}

#[test]
fn the_footer_counts_the_ticks_and_clear_empties_the_pill_and_keeps_the_list_open() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);
    assert_eq!(
        pill(&model, Pill::Label).list.unwrap().footer,
        PillFooter::Pick
    );

    tick(&mut model, Pill::Label, "No label");
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");

    assert_eq!(
        pill(&model, Pill::Label).list.unwrap().footer,
        PillFooter::Selected(3)
    );
    assert_eq!(copy::selected_count(3), "3 selected");
    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );
    send(&mut model, Intent::ClearPill { pill: Pill::Label });
    let view = pill(&model, Pill::Label);
    assert!(view.open && !view.applied);
    let list = view.list.unwrap();
    assert_eq!(list.footer, PillFooter::Pick);
    assert_eq!(list.mode, Some(LabelMode::Any));
    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "backend", "urgent"]
    );
}

#[test]
fn a_pill_with_no_value_in_scope_says_so_and_a_status_list_follows_the_scope() {
    let mut model = open(vec![]);

    open_list(&mut model, Pill::Status);
    let list = pill(&model, Pill::Status).list.unwrap();
    assert_eq!(list.values, vec![]);
    assert_eq!(
        list.empty.as_deref(),
        Some("No statuses in the loaded issues")
    );
    open_list(&mut model, Pill::Priority);
    assert_eq!(
        pill(&model, Pill::Priority).list.unwrap().empty.as_deref(),
        Some("No priorities in the loaded issues")
    );
    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );
    open_list(&mut model, Pill::Label);
    let list = pill(&model, Pill::Label).list.unwrap();
    assert_eq!(
        list.empty.as_deref(),
        Some("No labels in the loaded issues")
    );
}

#[test]
fn an_empty_project_still_offers_the_none_entries() {
    let mut model = open(vec![]);

    open_list(&mut model, Pill::Epic);
    assert_eq!(texts(&model, Pill::Epic), ["No epic"]);
    open_list(&mut model, Pill::Label);
    assert_eq!(texts(&model, Pill::Label), ["No label"]);
    open_list(&mut model, Pill::Assignee);
    assert_eq!(texts(&model, Pill::Assignee), ["Unassigned"]);
    assert_eq!(pill(&model, Pill::Epic).list, None);
}

#[test]
fn several_values_of_one_pill_widen_and_assignee_matches_by_account_id() {
    let mut model = mix();

    tick(&mut model, Pill::Priority, "High");
    tick(&mut model, Pill::Priority, "Low");
    assert_eq!(sorted(&model), ["A-1", "A-4"]);
    send(
        &mut model,
        Intent::ClearPill {
            pill: Pill::Priority,
        },
    );

    tick(&mut model, Pill::Assignee, "Dana Lee (…222222)");
    assert_eq!(keys(&model), ["A-2"]);
    tick(&mut model, Pill::Assignee, "Unassigned");
    assert_eq!(sorted(&model), ["A-2", "A-3"]);
}

#[test]
fn pills_and_type_and_text_narrow_together() {
    let mut model = mix();

    tick(&mut model, Pill::Status, "To Do");
    tick(&mut model, Pill::Label, "urgent");
    assert_eq!(keys(&model), ["A-1"]);
    send(&mut model, Intent::ClearPill { pill: Pill::Label });
    tick(&mut model, Pill::Epic, "No epic");
    assert_eq!(keys(&model), ["A-3"]);
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-4".to_string(),
    }));
    assert_eq!(shown_no_match(&model), copy::NO_MATCH);
}

fn shown_no_match(model: &AppModel) -> String {
    match super::shown(model).1 {
        Shown::NoMatch { line, .. } => line,
        other => panic!("expected the filtered-empty state, got {other:?}"),
    }
}

#[test]
fn labels_match_any_by_default_and_all_when_the_mode_says_so() {
    let mut model = mix();

    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");
    assert_eq!(sorted(&model), ["A-1", "A-2", "A-4"]);
    assert_eq!(
        value_text(&model, Pill::Label).as_deref(),
        Some("2 labels, any")
    );

    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );

    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        value_text(&model, Pill::Label).as_deref(),
        Some("2 labels, all")
    );
    assert_eq!(
        pill(&model, Pill::Label).list.unwrap().mode,
        Some(LabelMode::All)
    );
    assert!(!texts(&model, Pill::Label).contains(&copy::NO_LABEL.to_string()));
}

#[test]
fn a_none_tick_drops_when_the_mode_turns_to_all_and_other_pills_keep_no_mode() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "No label");
    tick(&mut model, Pill::Label, "backend");
    assert_eq!(sorted(&model), ["A-1", "A-2", "A-3"]);

    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );

    assert_eq!(sorted(&model), ["A-1", "A-2"]);
    assert_eq!(ticked(&model, Pill::Label), ["backend"]);
    open_list(&mut model, Pill::Epic);
    assert_eq!(pill(&model, Pill::Epic).list.unwrap().mode, None);
}

#[test]
fn group_headers_count_what_passes_and_a_collapsed_group_stays_collapsed() {
    let mut model = mix();
    let header = |model: &AppModel| -> Vec<(String, usize)> {
        groups(model)
            .into_iter()
            .map(|group| (super::head_count(&group.head), group.head.name))
            .map(|(count, name)| (name, count))
            .collect()
    };
    assert_eq!(
        header(&model),
        [("In progress".to_string(), 2), ("To do".to_string(), 2)]
    );
    model.update(Msg::Intent(Intent::ToggleGroup {
        id: groups(&model)[0].head.id.clone(),
    }));

    tick(&mut model, Pill::Label, "backend");

    assert_eq!(
        header(&model),
        [("In progress".to_string(), 1), ("To do".to_string(), 1)]
    );
    assert!(!groups(&model)[0].head.expanded);
    assert!(groups(&model)[1].head.expanded);
}

#[test]
fn show_done_adds_done_issues_that_pass_the_ticks() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    toggle_done(
        &mut model,
        IssuesPage {
            rows: vec![
                labelled(row("A-8", "Done"), &["backend"]),
                row("A-9", "Done"),
            ],
        },
    );

    assert_eq!(sorted(&model), ["A-1", "A-2", "A-8"]);
}

#[test]
fn a_label_chip_ticks_the_label_without_opening_the_list_and_never_twice() {
    let mut model = mix();

    send(
        &mut model,
        Intent::TickLabel {
            label: "urgent".to_string(),
        },
    );
    send(
        &mut model,
        Intent::TickLabel {
            label: "urgent".to_string(),
        },
    );

    assert_eq!(sorted(&model), ["A-1", "A-4"]);
    assert_eq!(value_text(&model, Pill::Label).as_deref(), Some("urgent"));
    assert!(!pill(&model, Pill::Label).open);
}

#[test]
fn a_label_chip_ticks_a_label_the_scope_does_not_hold_and_the_list_shows_it() {
    let mut model = mix();
    send(
        &mut model,
        Intent::TickLabel {
            label: "gone".to_string(),
        },
    );
    assert_eq!(shown_no_match(&model), copy::NO_MATCH);

    open_list(&mut model, Pill::Label);

    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "backend", "gone", "urgent"]
    );
}

#[test]
fn the_pill_value_reads_the_one_choice_or_the_count() {
    let mut model = mix();

    tick(&mut model, Pill::Epic, "A-100 Alpha launch");
    assert_eq!(
        value_text(&model, Pill::Epic).as_deref(),
        Some("Alpha launch")
    );
    assert_eq!(pill(&model, Pill::Epic).label, "Epic: Alpha launch");
    tick(&mut model, Pill::Epic, "A-101");
    assert_eq!(value_text(&model, Pill::Epic).as_deref(), Some("2 epics"));
    tick(&mut model, Pill::Assignee, "Omar Haddad");
    tick(&mut model, Pill::Assignee, "Unassigned");
    assert_eq!(
        value_text(&model, Pill::Assignee).as_deref(),
        Some("2 people")
    );
    tick(&mut model, Pill::Epic, "A-100 Alpha launch");
    assert_eq!(value_text(&model, Pill::Epic).as_deref(), Some("A-101"));
}

#[test]
fn a_refresh_keeps_the_ticks_and_a_project_switch_clears_them_without_a_read() {
    let mut model = mix();
    select(&mut model, "B");
    select(&mut model, "A");
    tick(&mut model, Pill::Priority, "Medium");
    tick(&mut model, Pill::Label, "backend");

    let generation = super::load_generation(&model);

    answer_rows(&mut model, generation, mix_rows());

    assert_eq!(keys(&model), ["A-2"]);
    assert!(pill(&model, Pill::Label).open);

    select(&mut model, "B");

    assert!(
        toolbar(&model)
            .filters
            .pills
            .iter()
            .all(|view| !view.applied && !view.open)
    );
}

#[test]
fn the_tooltip_query_carries_the_ticks_in_a_fixed_order() {
    let mut model = mix();
    tick(&mut model, Pill::Status, "To Do");
    tick(&mut model, Pill::Priority, "High");
    tick(&mut model, Pill::Assignee, "Unassigned");
    tick(&mut model, Pill::Assignee, "Omar Haddad");
    tick(&mut model, Pill::Label, "No label");
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Epic, "A-101");
    tick(&mut model, Pill::Epic, "No epic");

    let query = jql(&model);

    assert_eq!(
        query,
        "project = A AND issuetype in standardIssueTypes() AND (parent in (A-101) OR parent is EMPTY) AND (labels in (\"backend\") OR labels is EMPTY) AND (assignee in (\"acc-omar-333333\") OR assignee is EMPTY) AND priority in (\"High\") AND status in (\"To Do\") AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );
}

#[test]
fn a_label_with_a_quote_and_a_backslash_is_escaped_in_the_query() {
    let mut model = open(vec![labelled(row("A-1", "To Do"), &["a\"b\\c"])]);

    tick(&mut model, Pill::Label, "a\"b\\c");

    assert!(jql(&model).contains(r#"labels in ("a\"b\\c")"#));
}

#[test]
fn the_all_mode_writes_one_clause_per_label() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");

    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );

    let query = jql(&model);
    assert!(
        query.contains(r#"labels = "backend" AND labels = "urgent""#),
        "{query}"
    );
}

#[test]
fn clear_filters_empties_every_pill_and_closes_the_list() {
    let mut model = mix();
    tick(&mut model, Pill::Priority, "High");
    tick(&mut model, Pill::Label, "backend");

    model.update(Msg::Intent(Intent::ClearFilters));

    assert_eq!(sorted(&model), ["A-1", "A-2", "A-3", "A-4"]);
    assert!(
        toolbar(&model)
            .filters
            .pills
            .iter()
            .all(|view| !view.applied && !view.open)
    );
}

#[test]
fn removing_a_pill_clears_its_ticks_and_closes_its_list() {
    let mut model = mix();
    tick(&mut model, Pill::Priority, "High");

    send(
        &mut model,
        Intent::RemovePill {
            pill: Pill::Priority,
        },
    );

    assert_eq!(sorted(&model), ["A-1", "A-2", "A-3", "A-4"]);
    assert!(!pill(&model, Pill::Priority).open);
}

#[test]
fn a_status_tick_no_issue_passes_is_a_filtered_empty_and_an_empty_project_is_not() {
    let mut model = open(vec![row("A-1", "To Do")]);
    tick(&mut model, Pill::Status, "To Do");
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "zzz".to_string(),
    }));
    assert_eq!(shown_no_match(&model), copy::NO_MATCH);
    assert!(toolbar(&model).filters.clear.unwrap().enabled);

    let empty = open(vec![]);
    assert!(matches!(super::shown(&empty).1, Shown::Empty { .. }));
}

#[test]
fn the_pills_are_disabled_under_the_skeleton_and_the_load_error_and_enabled_under_a_banner() {
    let mut model = model();
    assert!(
        toolbar(&model)
            .filters
            .pills
            .iter()
            .all(|view| !view.enabled)
    );
    assert!(send(&mut model, Intent::TogglePill { pill: Pill::Epic }).is_empty());
    assert!(toolbar(&model).filters.pills.iter().all(|view| !view.open));

    refuse(&mut model, "A", 1);
    assert!(
        toolbar(&model)
            .filters
            .pills
            .iter()
            .all(|view| !view.enabled)
    );

    let mut model = mix();
    open_list(&mut model, Pill::Epic);
    refuse_later(&mut model);
    assert!(banner(&model).is_some());
    assert!(
        toolbar(&model)
            .filters
            .pills
            .iter()
            .all(|view| view.enabled)
    );
}

fn set_mode(model: &mut AppModel, mode: LabelMode) {
    send(model, Intent::SetLabelMode { mode });
}

fn mode_of(model: &mut AppModel) -> Option<LabelMode> {
    open_list(model, Pill::Label);
    pill(model, Pill::Label).list.unwrap().mode
}

#[test]
fn the_mode_survives_an_untick_and_a_refresh_and_resets_on_remove_clear_clear_filters_and_a_switch()
{
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    set_mode(&mut model, LabelMode::All);
    tick(&mut model, Pill::Label, "backend");
    answer_rows(&mut model, 1, mix_rows());
    assert_eq!(mode_of(&mut model), Some(LabelMode::All));

    set_mode(&mut model, LabelMode::All);
    send(&mut model, Intent::RemovePill { pill: Pill::Label });
    assert_eq!(mode_of(&mut model), Some(LabelMode::Any));

    set_mode(&mut model, LabelMode::All);
    send(&mut model, Intent::ClearPill { pill: Pill::Label });
    assert_eq!(mode_of(&mut model), Some(LabelMode::Any));

    set_mode(&mut model, LabelMode::All);
    send(&mut model, Intent::ClearFilters);
    assert_eq!(mode_of(&mut model), Some(LabelMode::Any));

    set_mode(&mut model, LabelMode::All);
    select(&mut model, "B");
    select(&mut model, "A");
    assert_eq!(mode_of(&mut model), Some(LabelMode::Any));
}

#[test]
fn a_row_label_joins_the_ticks_and_keeps_the_none_entry_and_the_mode() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "No label");
    tick(&mut model, Pill::Label, "backend");

    send(
        &mut model,
        Intent::TickLabel {
            label: "urgent".to_string(),
        },
    );

    assert_eq!(
        value_text(&model, Pill::Label).as_deref(),
        Some("3 labels, any")
    );
    assert_eq!(
        ticked(&model, Pill::Label),
        ["No label", "backend", "urgent"]
    );

    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    set_mode(&mut model, LabelMode::All);
    send(
        &mut model,
        Intent::TickLabel {
            label: "urgent".to_string(),
        },
    );

    assert_eq!(
        value_text(&model, Pill::Label).as_deref(),
        Some("2 labels, all")
    );
    assert_eq!(mode_of(&mut model), Some(LabelMode::All));
}

#[test]
fn each_pill_reads_its_one_value_and_its_plural_count() {
    let rows = vec![
        under(
            owned(
                rated(labelled(row("A-1", "To Do"), &["a"]), "1", "Highest"),
                PEOPLE[0].0,
                PEOPLE[0].1,
            ),
            "A-100",
            Some("Alpha"),
        ),
        under(
            owned(
                rated(labelled(row("A-2", "In Progress"), &["b"]), "2", "High"),
                PEOPLE[1].0,
                PEOPLE[1].1,
            ),
            "A-101",
            Some("Beta"),
        ),
        owned(
            rated(
                labelled(in_progress("A-3", "Blocked"), &["c"]),
                "3",
                "Medium",
            ),
            PEOPLE[2].0,
            PEOPLE[2].1,
        ),
    ];
    let mut model = open(rows);
    let one = |model: &mut AppModel, which: Pill, text: &str| {
        tick(model, which, text);
        let shown = value_text(model, which);
        tick(model, which, text);
        shown
    };

    assert_eq!(
        one(&mut model, Pill::Assignee, "Dana Lee (…111111)").as_deref(),
        Some("Dana Lee (…111111)")
    );
    assert_eq!(
        one(&mut model, Pill::Assignee, "Omar Haddad").as_deref(),
        Some("Omar Haddad")
    );
    assert_eq!(
        one(&mut model, Pill::Epic, "No epic").as_deref(),
        Some("No epic")
    );
    assert_eq!(
        one(&mut model, Pill::Label, "No label").as_deref(),
        Some("No label")
    );
    assert_eq!(
        one(&mut model, Pill::Priority, "High").as_deref(),
        Some("High")
    );
    assert_eq!(
        one(&mut model, Pill::Status, "Blocked").as_deref(),
        Some("Blocked")
    );

    for (which, plural) in [
        (Pill::Epic, "3 epics"),
        (Pill::Label, "3 labels, any"),
        (Pill::Assignee, "3 people"),
        (Pill::Priority, "3 priorities"),
        (Pill::Status, "3 statuses"),
    ] {
        let values: Vec<String> = {
            open_list(&mut model, which);
            pill(&model, which)
                .list
                .unwrap()
                .values
                .into_iter()
                .map(|value| value.text)
                .take(3)
                .collect()
        };
        for text in &values {
            tick(&mut model, which, text);
        }
        assert_eq!(value_text(&model, which).as_deref(), Some(plural));
    }
}

#[test]
fn the_query_runs_priorities_in_list_order_and_all_mode_writes_each_label_once() {
    let mut model = mix();
    tick(&mut model, Pill::Priority, "Medium");
    tick(&mut model, Pill::Priority, "High");
    assert_eq!(
        jql(&model),
        "project = A AND issuetype in standardIssueTypes() AND priority in (\"High\", \"Medium\") AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );

    let mut model = mix();
    send(
        &mut model,
        Intent::ChooseType {
            id: Some("1".to_string()),
        },
    );
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");
    set_mode(&mut model, LabelMode::All);
    tick(&mut model, Pill::Status, "In Progress");
    assert_eq!(
        jql(&model),
        "project = A AND issuetype = \"Task\" AND labels = \"backend\" AND labels = \"urgent\" AND status in (\"In Progress\") AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );

    let mut model = mix();
    set_mode(&mut model, LabelMode::All);
    assert!(!jql(&model).contains("labels"));
}

fn refuse_later(model: &mut AppModel) {
    select(model, "B");
    select(model, "A");
    let generation = super::load_generation(model);
    refuse(model, "A", generation);
}

fn epic_of(mut row: IssueRow, key: &str, summary: &str, category: Option<&str>) -> IssueRow {
    row.fields.parent = Some(ParentRef {
        key: key.to_string(),
        fields: Some(ParentFields {
            summary: summary.to_string(),
            status: category.map(|key| Status {
                id: "1".to_string(),
                name: key.to_string(),
                status_category: Some(StatusCategory {
                    key: key.to_string(),
                }),
            }),
            issuetype: None,
        }),
    });
    row
}

fn search(model: &mut AppModel, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SetPillSearch {
            text: text.to_string(),
        },
    )
}

fn list(model: &AppModel, which: Pill) -> PillList {
    pill(model, which).list.unwrap()
}

fn highlighted(model: &AppModel, which: Pill) -> Option<String> {
    let list = list(model, which);
    let token = list.highlight?;
    list.values
        .into_iter()
        .find(|value| value.token == token)
        .map(|value| value.text)
}

fn counted(model: &AppModel, which: Pill) -> Vec<(String, usize)> {
    list(model, which)
        .values
        .into_iter()
        .map(|value| (value.text, value.count.unwrap()))
        .collect()
}

fn step(model: &mut AppModel, down: bool) {
    send(model, Intent::MoveValueHighlight { down });
}

#[test]
fn typing_narrows_the_values_by_trimmed_case_folded_contains_on_the_shown_text() {
    let mut model = mix();
    open_list(&mut model, Pill::Epic);

    search(&mut model, "  a-100 ALPHA ");
    assert_eq!(texts(&model, Pill::Epic), ["A-100 Alpha launch"]);
    search(&mut model, "no epic");
    assert_eq!(texts(&model, Pill::Epic), ["No epic"]);

    open_list(&mut model, Pill::Assignee);
    search(&mut model, "222222");
    assert_eq!(texts(&model, Pill::Assignee), ["Dana Lee (…222222)"]);
    search(&mut model, "unassigned");
    assert_eq!(texts(&model, Pill::Assignee), ["Unassigned"]);

    open_list(&mut model, Pill::Label);
    search(&mut model, "No Label");
    assert_eq!(texts(&model, Pill::Label), ["No label"]);
}

#[test]
fn blank_only_text_lists_every_value_and_the_box_keeps_the_blanks() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);

    search(&mut model, "   ");

    let view = list(&model, Pill::Label);
    assert_eq!(view.search.text, "   ");
    assert_eq!(view.nothing, None);
    assert_eq!(
        texts(&model, Pill::Label),
        ["No label", "backend", "urgent"]
    );
    search(&mut model, "");
    assert_eq!(list(&model, Pill::Label).search.text, "");
    assert_eq!(texts(&model, Pill::Label).len(), 3);
}

#[test]
fn a_search_hides_a_ticked_value_without_unticking_or_uncounting_it() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");

    search(&mut model, "back");

    assert_eq!(texts(&model, Pill::Label), ["backend"]);
    assert_eq!(list(&model, Pill::Label).footer, PillFooter::Selected(2));
    assert_eq!(
        value_text(&model, Pill::Label).as_deref(),
        Some("2 labels, any")
    );
    search(&mut model, "");
    assert_eq!(ticked(&model, Pill::Label), ["backend", "urgent"]);
}

#[test]
fn nothing_matching_says_so_and_keeps_the_footer_and_the_mode_choice() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");

    search(&mut model, " zzz ");

    let view = list(&model, Pill::Label);
    assert_eq!(view.values, vec![]);
    assert_eq!(view.nothing, Some("Nothing matches \"zzz\"".to_string()));
    assert_eq!(view.empty, None);
    assert_eq!(view.footer, PillFooter::Selected(1));
    assert_eq!(view.mode, Some(LabelMode::Any));
    assert_eq!(view.highlight, None);
}

#[test]
fn a_list_with_no_values_keeps_the_search_box_and_the_no_values_message() {
    let mut model = open(vec![]);
    open_list(&mut model, Pill::Status);

    search(&mut model, "x");

    let view = list(&model, Pill::Status);
    assert_eq!(view.search.text, "x");
    assert_eq!(
        view.empty.as_deref(),
        Some("No statuses in the loaded issues")
    );
    assert_eq!(view.nothing, None);
}

#[test]
fn the_text_survives_ticks_and_clear_and_goes_when_the_list_closes_or_the_project_changes() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);
    search(&mut model, "e");
    tick(&mut model, Pill::Label, "backend");
    assert_eq!(list(&model, Pill::Label).search.text, "e");
    tick(&mut model, Pill::Label, "backend");
    assert_eq!(list(&model, Pill::Label).search.text, "e");
    send(&mut model, Intent::ClearPill { pill: Pill::Label });
    assert_eq!(list(&model, Pill::Label).search.text, "e");
    let revision = list(&model, Pill::Label).search.revision;

    send(&mut model, Intent::TogglePill { pill: Pill::Label });
    send(&mut model, Intent::TogglePill { pill: Pill::Label });

    let view = list(&model, Pill::Label);
    assert_eq!(view.search.text, "");
    assert!(view.search.revision > revision);
    assert_eq!(view.values.len(), 3);

    search(&mut model, "u");
    select(&mut model, "B");
    select(&mut model, "A");
    open_list(&mut model, Pill::Label);
    assert_eq!(list(&model, Pill::Label).search.text, "");
}

#[test]
fn a_search_a_step_a_tick_and_a_close_send_nothing() {
    let mut model = mix();
    let mut sent = Vec::new();
    for intent in [
        Intent::TogglePill { pill: Pill::Epic },
        Intent::SetPillSearch {
            text: "alpha".to_string(),
        },
        Intent::MoveValueHighlight { down: true },
        Intent::ToggleHighlightedValue,
        Intent::ToggleHighlightedValue,
        Intent::ClearPill { pill: Pill::Epic },
        Intent::ClosePill,
        Intent::ClosePill,
    ] {
        sent.extend(send(&mut model, intent));
    }
    assert!(sent.is_empty());
}

#[test]
fn each_count_is_the_issues_passing_the_rest_with_that_value_alone() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);
    assert_eq!(
        counted(&model, Pill::Label),
        [
            ("No label".to_string(), 1),
            ("backend".to_string(), 2),
            ("urgent".to_string(), 2),
        ]
    );
    open_list(&mut model, Pill::Epic);
    assert_eq!(
        counted(&model, Pill::Epic),
        [
            ("No epic".to_string(), 2),
            ("A-101".to_string(), 1),
            ("A-100 Alpha launch".to_string(), 1),
        ]
    );

    tick(&mut model, Pill::Priority, "High");
    open_list(&mut model, Pill::Assignee);
    let before = counted(&model, Pill::Assignee);
    assert_eq!(
        before,
        [
            ("Unassigned".to_string(), 0),
            ("Dana Lee (…111111)".to_string(), 1),
            ("Dana Lee (…222222)".to_string(), 0),
            ("Omar Haddad".to_string(), 0),
        ]
    );
    tick(&mut model, Pill::Assignee, "Omar Haddad");
    assert_eq!(counted(&model, Pill::Assignee), before);
}

#[test]
fn the_counts_follow_the_text_the_type_and_the_label_mode() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);
    let any = counted(&model, Pill::Label);
    set_mode(&mut model, LabelMode::All);
    let all = counted(&model, Pill::Label);
    assert_eq!(
        all,
        any.into_iter()
            .filter(|(text, _)| text != "No label")
            .collect::<Vec<_>>()
    );

    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-4".to_string(),
    }));
    assert_eq!(
        counted(&model, Pill::Label),
        [("backend".to_string(), 0), ("urgent".to_string(), 1)]
    );
}

#[test]
fn a_value_with_no_issue_in_scope_stays_listed_ticked_with_a_zero_count() {
    let mut model = mix();
    tick(&mut model, Pill::Status, "To Do");

    model.update(Msg::Intent(Intent::SetFilterText {
        text: "zzz".to_string(),
    }));

    let status = list(&model, Pill::Status);
    let to_do = status
        .values
        .iter()
        .find(|value| value.text == "To Do")
        .unwrap();
    assert!(to_do.ticked);
    assert_eq!(to_do.count, Some(0));
    assert_eq!(to_do.label, "To Do, 0 issues");
    let backend = {
        open_list(&mut model, Pill::Label);
        list(&model, Pill::Label)
            .values
            .into_iter()
            .find(|value| value.text == "backend")
            .unwrap()
    };
    assert_eq!(backend.label, "backend, 0 issues");
    assert_eq!(copy::value_label("x", 1), "x, 1 issue");
}

#[test]
fn the_first_shown_value_is_highlighted_at_open_and_after_each_text_change() {
    let mut model = mix();
    open_list(&mut model, Pill::Epic);
    assert_eq!(highlighted(&model, Pill::Epic).as_deref(), Some("No epic"));

    search(&mut model, "alpha");
    assert_eq!(
        highlighted(&model, Pill::Epic).as_deref(),
        Some("A-100 Alpha launch")
    );
    search(&mut model, "A-10");
    assert_eq!(highlighted(&model, Pill::Epic).as_deref(), Some("A-101"));
    search(&mut model, "zzz");
    assert_eq!(list(&model, Pill::Epic).highlight, None);
    search(&mut model, "");
    assert_eq!(highlighted(&model, Pill::Epic).as_deref(), Some("No epic"));
}

#[test]
fn the_highlight_stays_on_its_value_and_falls_back_when_that_value_leaves() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);
    step(&mut model, true);
    step(&mut model, true);
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("urgent"));

    tick(&mut model, Pill::Label, "backend");
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));
    step(&mut model, true);
    set_mode(&mut model, LabelMode::All);
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("urgent"));
    send(&mut model, Intent::ClearPill { pill: Pill::Label });
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("urgent"));

    search(&mut model, "back");
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));
    search(&mut model, "zzz");
    assert_eq!(list(&model, Pill::Label).highlight, None);
    search(&mut model, "");
    assert_eq!(
        highlighted(&model, Pill::Label).as_deref(),
        Some("No label")
    );
}

#[test]
fn down_and_up_step_without_wrapping_and_enter_toggles_the_highlighted_value() {
    let mut model = mix();
    open_list(&mut model, Pill::Label);

    step(&mut model, false);
    assert_eq!(
        highlighted(&model, Pill::Label).as_deref(),
        Some("No label")
    );
    for _ in 0..5 {
        step(&mut model, true);
    }
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("urgent"));
    step(&mut model, false);
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));

    send(&mut model, Intent::ToggleHighlightedValue);
    assert_eq!(ticked(&model, Pill::Label), ["backend"]);
    assert_eq!(sorted(&model), ["A-1", "A-2"]);
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));
    send(&mut model, Intent::ToggleHighlightedValue);
    assert_eq!(ticked(&model, Pill::Label), Vec::<String>::new());
    assert!(pill(&model, Pill::Label).open);

    search(&mut model, "zzz");
    send(&mut model, Intent::ToggleHighlightedValue);
    assert_eq!(ticked(&model, Pill::Label), Vec::<String>::new());
}

#[test]
fn a_value_intent_with_no_list_open_does_nothing() {
    let mut model = mix();

    for intent in [
        Intent::ToggleHighlightedValue,
        Intent::MoveValueHighlight { down: true },
        Intent::SetPillSearch {
            text: "x".to_string(),
        },
        Intent::HighlightValue {
            token: "nope".to_string(),
        },
        Intent::ClosePill,
    ] {
        assert!(send(&mut model, intent).is_empty());
    }
    assert!(toolbar(&model).filters.clear.is_none());
    assert!(toolbar(&model).filters.pills.iter().all(|view| !view.open));
}

#[test]
fn highlighting_a_value_and_ticking_one_move_the_highlight_to_it() {
    let mut model = mix();
    open_list(&mut model, Pill::Assignee);
    let third = list(&model, Pill::Assignee).values[2].token.clone();

    send(
        &mut model,
        Intent::HighlightValue {
            token: third.clone(),
        },
    );
    assert_eq!(list(&model, Pill::Assignee).highlight, Some(third.clone()));
    send(
        &mut model,
        Intent::HighlightValue {
            token: "missing".to_string(),
        },
    );
    assert_eq!(list(&model, Pill::Assignee).highlight, Some(third));

    let fourth = list(&model, Pill::Assignee).values[3].token.clone();
    send(
        &mut model,
        Intent::ToggleValue {
            pill: Pill::Assignee,
            token: fourth.clone(),
        },
    );
    assert_eq!(list(&model, Pill::Assignee).highlight, Some(fourth));
}

#[test]
fn clear_keeps_the_list_and_the_text_and_leaves_no_highlight_when_nothing_matches() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    tick(&mut model, Pill::Label, "urgent");
    search(&mut model, "zzz");

    send(&mut model, Intent::ClearPill { pill: Pill::Label });

    let view = list(&model, Pill::Label);
    assert_eq!(view.search.text, "zzz");
    assert_eq!(view.footer, PillFooter::Pick);
    assert_eq!(view.highlight, None);
    assert!(!pill(&model, Pill::Label).applied);
}

#[test]
fn closing_the_list_keeps_every_filter_and_clears_the_text() {
    let mut model = mix();
    tick(&mut model, Pill::Epic, "A-100 Alpha launch");
    model.update(Msg::Intent(Intent::SetFilterText {
        text: "A-1".to_string(),
    }));
    search(&mut model, "alpha");

    send(&mut model, Intent::ClosePill);

    assert!(!pill(&model, Pill::Epic).open);
    assert_eq!(keys(&model), ["A-1"]);
    assert_eq!(
        value_text(&model, Pill::Epic).as_deref(),
        Some("Alpha launch")
    );
    open_list(&mut model, Pill::Epic);
    assert_eq!(list(&model, Pill::Epic).search.text, "");
}

fn grouped_rows() -> Vec<IssueRow> {
    vec![
        epic_of(
            row("A-1", "In Progress"),
            "A-10",
            "Beta",
            Some("indeterminate"),
        ),
        epic_of(row("A-2", "In Progress"), "A-11", "Zed", Some("done")),
        epic_of(row("A-3", "In Progress"), "A-12", "Alpha", Some("new")),
        epic_of(row("A-4", "In Progress"), "A-13", "No category", None),
        epic_of(row("A-5", "In Progress"), "A-14", "Odd", Some("mystery")),
        row("A-6", "In Progress"),
    ]
}

fn groups_of(model: &AppModel) -> Vec<(String, Option<EpicGroup>)> {
    list(model, Pill::Epic)
        .values
        .into_iter()
        .map(|value| (value.text, value.group))
        .collect()
}

#[test]
fn epics_list_as_no_epic_then_open_then_done_and_an_unknown_category_is_open() {
    let mut model = open(grouped_rows());

    open_list(&mut model, Pill::Epic);

    assert_eq!(
        groups_of(&model),
        [
            ("No epic".to_string(), None),
            ("A-12 Alpha".to_string(), Some(EpicGroup::Open)),
            ("A-10 Beta".to_string(), Some(EpicGroup::Open)),
            ("A-13 No category".to_string(), Some(EpicGroup::Open)),
            ("A-14 Odd".to_string(), Some(EpicGroup::Open)),
            ("A-11 Zed".to_string(), Some(EpicGroup::Done)),
        ]
    );
    for which in [Pill::Label, Pill::Assignee, Pill::Priority, Pill::Status] {
        open_list(&mut model, which);
        assert!(
            list(&model, which)
                .values
                .iter()
                .all(|value| value.group.is_none())
        );
    }
}

#[test]
fn issues_that_disagree_on_an_epics_category_let_the_last_loaded_decide() {
    let mut model = open(vec![
        epic_of(row("A-1", "To Do"), "A-10", "Same", Some("new")),
        epic_of(row("A-2", "To Do"), "A-10", "Same", Some("done")),
    ]);

    open_list(&mut model, Pill::Epic);

    assert_eq!(
        groups_of(&model),
        [
            ("No epic".to_string(), None),
            ("A-10 Same".to_string(), Some(EpicGroup::Done)),
        ]
    );
}

#[test]
fn a_ticked_epic_no_issue_names_keeps_its_last_group_and_unticking_forgets_it() {
    let mut model = open(grouped_rows());
    select(&mut model, "B");
    select(&mut model, "A");
    tick(&mut model, Pill::Epic, "A-11 Zed");

    let generation = super::load_generation(&model);

    answer_rows(&mut model, generation, vec![row("A-6", "To Do")]);

    open_list(&mut model, Pill::Epic);
    assert_eq!(
        groups_of(&model),
        [
            ("No epic".to_string(), None),
            ("A-11 Zed".to_string(), Some(EpicGroup::Done)),
        ]
    );
    tick(&mut model, Pill::Epic, "A-11 Zed");
    let generation = super::load_generation(&model);
    answer_rows(&mut model, generation, vec![row("A-6", "To Do")]);
    assert_eq!(texts(&model, Pill::Epic), ["No epic"]);
}

#[test]
fn a_search_that_matches_only_open_epics_leaves_no_done_entry() {
    let mut model = open(grouped_rows());
    open_list(&mut model, Pill::Epic);

    search(&mut model, "alpha");

    assert_eq!(
        groups_of(&model),
        [("A-12 Alpha".to_string(), Some(EpicGroup::Open))]
    );
}

#[test]
fn a_parent_with_no_summary_in_the_page_still_reads_its_epic_category() {
    let mut row_a = row("A-1", "To Do");
    row_a.fields.parent = Some(ParentRef {
        key: "A-10".to_string(),
        fields: None,
    });
    let mut model = open(vec![row_a]);

    open_list(&mut model, Pill::Epic);

    assert_eq!(
        groups_of(&model),
        [
            ("No epic".to_string(), None),
            ("A-10".to_string(), Some(EpicGroup::Open)),
        ]
    );
}

#[test]
fn the_counts_cover_only_the_issues_of_the_chosen_type_and_of_every_other_pill() {
    let mut model = open(vec![
        labelled(row("A-1", "To Do"), &["backend", "urgent"]),
        bugged(labelled(row("A-2", "To Do"), &["backend"])),
        labelled(row("A-3", "In Progress"), &["backend"]),
    ]);
    open_list(&mut model, Pill::Label);
    assert_eq!(
        counted(&model, Pill::Label),
        [
            ("No label".to_string(), 0),
            ("backend".to_string(), 3),
            ("urgent".to_string(), 1)
        ]
    );

    send(
        &mut model,
        Intent::ChooseType {
            id: Some("1".to_string()),
        },
    );
    assert_eq!(
        counted(&model, Pill::Label),
        [
            ("No label".to_string(), 0),
            ("backend".to_string(), 2),
            ("urgent".to_string(), 1)
        ]
    );

    tick(&mut model, Pill::Status, "To Do");
    open_list(&mut model, Pill::Label);
    assert_eq!(
        counted(&model, Pill::Label),
        [
            ("No label".to_string(), 0),
            ("backend".to_string(), 1),
            ("urgent".to_string(), 1)
        ]
    );
}

fn two_pages() -> (AppModel, Vec<Cmd>) {
    let mut model = model();
    let pending = answered_cut(
        &mut model,
        "A",
        1,
        IssuesPage {
            rows: vec![labelled(row("A-1", "In Progress"), &["backend"])],
        },
        "p2",
    );
    (model, pending)
}

fn second_page(model: &mut AppModel, pending: &[Cmd]) {
    later_page(
        model,
        pending,
        IssuesPage {
            rows: vec![labelled(row("A-2", "In Progress"), &["urgent", "backend"])],
        },
    );
}

#[test]
fn a_page_that_lands_keeps_the_highlight_on_its_value_and_refreshes_the_counts() {
    let (mut model, pending) = two_pages();
    open_list(&mut model, Pill::Label);
    step(&mut model, true);
    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));

    second_page(&mut model, &pending);

    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("backend"));
    assert_eq!(
        counted(&model, Pill::Label),
        [
            ("No label".to_string(), 0),
            ("backend".to_string(), 2),
            ("urgent".to_string(), 1)
        ]
    );
}

#[test]
fn a_page_that_lands_settles_the_highlight_on_the_first_shown_value_when_none_was_shown() {
    let (mut model, pending) = two_pages();
    open_list(&mut model, Pill::Label);
    search(&mut model, "urgent");
    assert_eq!(list(&model, Pill::Label).highlight, None);

    second_page(&mut model, &pending);

    assert_eq!(highlighted(&model, Pill::Label).as_deref(), Some("urgent"));
    assert_eq!(counted(&model, Pill::Label), [("urgent".to_string(), 1)]);
}
