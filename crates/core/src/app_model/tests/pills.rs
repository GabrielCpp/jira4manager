use std::collections::HashMap;

use jira_api::{IssueRow, Myself, ParentFields, ParentRef, Priority};

use super::{
    Shown, banner, done_cmd, flow, groups, keys, kind, later, model, refuse, request, row, select,
    toggle, toolbar,
};
use crate::app_model::{AppModel, Cmd, IssuesPage, Msg, Opened};
use crate::copy;
use crate::snapshot::{Intent, LabelMode, Pill, PillFooter, PillView};

const PEOPLE: [(&str, &str); 3] = [
    ("acc-dana-111111", "Dana Lee"),
    ("acc-dana-222222", "Dana Lee"),
    ("acc-omar-333333", "Omar Haddad"),
];

fn labelled(mut row: IssueRow, labels: &[&str]) -> IssueRow {
    row.fields.labels = labels.iter().map(|label| (*label).to_string()).collect();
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

fn under(mut row: IssueRow, key: &str, summary: Option<&str>) -> IssueRow {
    row.fields.parent = Some(ParentRef {
        key: key.to_string(),
        fields: summary.map(|summary| ParentFields {
            summary: summary.to_string(),
        }),
    });
    row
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
    answer_page(model, generation, IssuesPage { rows, next: None })
}

fn answer_page(model: &mut AppModel, generation: u64, page: IssuesPage) -> Vec<Cmd> {
    model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation,
        result: Ok(Opened {
            statuses: flow(),
            types: Some(vec![kind("1", "Task")]),
            epics: HashMap::new(),
            page,
        }),
    })
}

fn open(rows: Vec<IssueRow>) -> AppModel {
    let mut model = model();
    answer_rows(&mut model, 1, rows);
    model
}

fn mix() -> AppModel {
    open(mix_rows())
}

fn send(model: &mut AppModel, intent: Intent) -> Vec<Cmd> {
    model.update(Msg::Intent(intent))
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

fn tick(model: &mut AppModel, which: Pill, text: &str) {
    open_list(model, which);
    let token = pill(model, which)
        .list
        .unwrap()
        .values
        .into_iter()
        .find(|value| value.text == text)
        .unwrap_or_else(|| panic!("no value {text:?} in the {which:?} list"))
        .token;
    send(model, Intent::ToggleValue { pill: which, token });
}

fn ticked(model: &AppModel, which: Pill) -> Vec<String> {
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

fn cue(name: &str, account_id: &str) -> String {
    copy::same_name_cue(name, account_id)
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
            cue("Dana Lee", PEOPLE[0].0),
            cue("Dana Lee", PEOPLE[1].0),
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
            cue("Sam Ng", "ab12"),
            "sam ng".to_string(),
            cue("Sam Ng", "acc-sam-999999"),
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
        under(row("A-3", "In progress"), "A-2", Some("Zed")),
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
    let (generation, page) = done_cmd(&toggle(&mut model));
    later(
        &mut model,
        "A",
        generation,
        &page,
        IssuesPage {
            rows: vec![rated(row("A-8", "Done"), "1", "Highest")],
            next: None,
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

    answer_rows(&mut model, 3, vec![row("A-1", "To Do")]);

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
    answer_page(
        &mut model,
        1,
        IssuesPage {
            rows: vec![labelled(row("A-1", "To Do"), &["backend"])],
            next: Some(request("p2")),
        },
    );
    open_list(&mut model, Pill::Label);
    assert_eq!(texts(&model, Pill::Label), ["No label", "backend"]);

    later(
        &mut model,
        "A",
        1,
        &request("p2"),
        IssuesPage {
            rows: vec![labelled(row("A-2", "To Do"), &["urgent"])],
            next: None,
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
    assert_eq!(list.empty.as_deref(), Some(copy::pill_empty(Pill::Status)));
    open_list(&mut model, Pill::Priority);
    assert_eq!(
        pill(&model, Pill::Priority).list.unwrap().empty.as_deref(),
        Some(copy::pill_empty(Pill::Priority))
    );
    send(
        &mut model,
        Intent::SetLabelMode {
            mode: LabelMode::All,
        },
    );
    open_list(&mut model, Pill::Label);
    let list = pill(&model, Pill::Label).list.unwrap();
    assert_eq!(list.empty.as_deref(), Some(copy::pill_empty(Pill::Label)));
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

    tick(&mut model, Pill::Assignee, &cue("Dana Lee", PEOPLE[1].0));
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
            .map(|group| (group.name, group.count))
            .collect()
    };
    assert_eq!(
        header(&model),
        [("In Progress".to_string(), 2), ("To Do".to_string(), 2)]
    );
    model.update(Msg::Intent(Intent::ToggleGroup {
        id: groups(&model)[0].id.clone(),
    }));

    tick(&mut model, Pill::Label, "backend");

    assert_eq!(
        header(&model),
        [("In Progress".to_string(), 1), ("To Do".to_string(), 1)]
    );
    assert!(!groups(&model)[0].expanded);
    assert!(groups(&model)[1].expanded);
}

#[test]
fn show_done_adds_done_issues_that_pass_the_ticks() {
    let mut model = mix();
    tick(&mut model, Pill::Label, "backend");
    let (generation, page) = done_cmd(&toggle(&mut model));

    later(
        &mut model,
        "A",
        generation,
        &page,
        IssuesPage {
            rows: vec![
                labelled(row("A-8", "Done"), &["backend"]),
                row("A-9", "Done"),
            ],
            next: None,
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
    tick(&mut model, Pill::Priority, "High");
    tick(&mut model, Pill::Label, "backend");

    answer_rows(&mut model, 3, mix_rows());

    assert_eq!(keys(&model), ["A-1"]);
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
            rated(labelled(row("A-3", "Blocked"), &["c"]), "3", "Medium"),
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
        one(&mut model, Pill::Assignee, &cue("Dana Lee", PEOPLE[0].0)).as_deref(),
        Some(cue("Dana Lee", PEOPLE[0].0).as_str())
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
        "project = A AND issuetype = Task AND labels = \"backend\" AND labels = \"urgent\" AND status in (\"In Progress\") AND statusCategory != Done ORDER BY priority DESC, updated DESC"
    );

    let mut model = mix();
    set_mode(&mut model, LabelMode::All);
    assert!(!jql(&model).contains("labels"));
}

fn refuse_later(model: &mut AppModel) {
    select(model, "B");
    select(model, "A");
    refuse(model, "A", 3);
}
