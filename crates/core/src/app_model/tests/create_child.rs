use jira_api::{CreateField, IssueRow, JiraError, ParentRef, Status, StatusCategory};

use super::create::{
    answer_types, created, generation, read_of, refused, sent_create, submit, typed, view,
};
use super::create_epic::{epics_view, level_one, listing, load_of, rows, show_epics, types_read};
use super::{detail, main, model, select, send, server_error, settled};
use crate::app_model::{AppModel, Cmd, Gathered, IssuesPage, Msg, NewRow};
use crate::snapshot::{ChildrenView, Intent, Opens, ProgressView, Screen, Submit, ViewKind};
use crate::state::filters::levelled_types;
use crate::state::issues::{ISSUE_CAP, IssueList};
use crate::test_rows::{create_field, parent_field, row_with};

const EPIC: &str = "A-1";
const CHILD: &str = "A-9";

fn categorised(name: &str, category: &str) -> Status {
    Status {
        id: name.to_owned(),
        name: name.to_owned(),
        status_category: Some(StatusCategory {
            key: category.to_owned(),
        }),
    }
}

fn child(key: &str, category: &str) -> IssueRow {
    let mut row = row_with(key, &format!("Summary of {key}"), category);
    row.fields.status = categorised(category, category);
    row.fields.parent = Some(ParentRef {
        key: EPIC.to_owned(),
        fields: None,
    });
    row
}

fn children_of(count: usize) -> Vec<IssueRow> {
    (0..count)
        .map(|at| child(&format!("A-{}", at + 100), "new"))
        .collect()
}

fn gathered(rows: Vec<IssueRow>, capped: bool) -> Gathered {
    let mut list = IssueList::default();
    list.append(IssuesPage { rows, next: None }, 0);
    Gathered { list, capped }
}

fn pane_generation(cmds: &[Cmd]) -> u64 {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::LoadChildren { generation, .. } => Some(*generation),
            _ => None,
        })
        .unwrap()
}

fn query_of(cmds: &[Cmd]) -> (u64, u64, Vec<String>) {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::CountProgress {
                generation,
                serial,
                keys,
                ..
            } => Some((*generation, *serial, keys.clone())),
            _ => None,
        })
        .unwrap()
}

fn queried(cmds: &[Cmd]) -> Vec<Vec<String>> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::CountProgress { keys, .. } => Some(keys.clone()),
            _ => None,
        })
        .collect()
}

fn answer_children(
    model: &mut AppModel,
    key: &str,
    generation: u64,
    result: Result<Gathered, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::ChildrenLoaded {
        epoch: model.epoch,
        project: "A".to_owned(),
        key: key.to_owned(),
        generation,
        result,
    })
}

fn answer_progress(
    model: &mut AppModel,
    query: &(u64, u64, Vec<String>),
    rows: Vec<IssueRow>,
) -> Vec<Cmd> {
    model.update(Msg::ProgressCounted {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: query.0,
        serial: query.1,
        result: Ok(gathered(rows, false)),
    })
}

fn epics_listed() -> (AppModel, (u64, u64, Vec<String>)) {
    let mut model = model();
    let generation = show_epics(&mut model);
    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    let cmds = model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation,
        result: Ok(listing(
            vec![
                row_with(EPIC, "Checkout", "To Do"),
                row_with("A-2", "Other", "To Do"),
            ],
            false,
        )),
    });
    let query = query_of(&cmds);
    (model, query)
}

fn pane_open(section: Vec<IssueRow>, capped: bool) -> AppModel {
    let (mut model, query) = epics_listed();
    answer_progress(&mut model, &query, section.clone());
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    answer_children(&mut model, EPIC, generation, Ok(gathered(section, capped)));
    model.update(Msg::EpicRead {
        epoch: model.epoch,
        key: EPIC.to_owned(),
        generation,
        result: Ok(detail(EPIC, "Checkout")),
    });
    model
}

fn section(model: &AppModel) -> ChildrenView {
    main(model).epic_pane.unwrap().children.unwrap()
}

fn section_keys(model: &AppModel) -> Vec<String> {
    match section(model) {
        ChildrenView::Listed { rows, .. } => rows.into_iter().map(|row| row.key).collect(),
        _ => Vec::new(),
    }
}

fn section_progress(model: &AppModel) -> Option<ProgressView> {
    match section(model) {
        ChildrenView::Listed { progress, .. } => progress,
        _ => None,
    }
}

fn offered(model: &AppModel) -> bool {
    main(model).epic_pane.is_some_and(|pane| pane.new_child)
}

fn progress_of(model: &AppModel, key: &str) -> ProgressView {
    rows(model)
        .into_iter()
        .find(|row| row.key == key)
        .unwrap()
        .progress
}

fn counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: crate::copy::progress_text(done, total),
    }
}

fn open_child(model: &mut AppModel) -> Vec<Cmd> {
    send(
        model,
        Intent::OpenChildCreate {
            opener: Some("epic-new-child".to_owned()),
        },
    )
}

fn screens(model: &mut AppModel, generation: u64, screens: Vec<(&str, Vec<CreateField>)>) {
    model.update(Msg::ChildScreensLoaded {
        epoch: model.epoch,
        generation,
        result: Ok(screens
            .into_iter()
            .map(|(id, fields)| (level_zero(id), fields))
            .collect()),
    });
}

fn level_zero(id: &str) -> jira_api::IssueType {
    super::create::level(id, id, Some(0), false)
}

fn ready_child(model: &mut AppModel) -> u64 {
    let cmds = open_child(model);
    let generation = generation(&cmds);
    answer_types(model, generation, vec![level_zero("Story")]);
    screens(
        model,
        generation,
        vec![("Story", vec![parent_field(false)])],
    );
    generation
}

fn confirm(model: &mut AppModel) -> Vec<Cmd> {
    let generation = ready_child(model);
    typed(model, "Checkout step", "");
    sent_create(&submit(model));
    created(model, generation, CHILD)
}

fn row_read(model: &mut AppModel, result: Result<IssueRow, JiraError>) -> Vec<Cmd> {
    model.update(Msg::NewRowRead {
        epoch: model.epoch,
        project: "A".to_owned(),
        key: CHILD.to_owned(),
        of: NewRow::Child {
            epic: EPIC.to_owned(),
        },
        result,
    })
}

fn refresh_children(model: &mut AppModel) -> u64 {
    pane_generation(&send(model, Intent::Refresh))
}

#[test]
fn new_child_issue_follows_what_the_section_shows() {
    let (mut model, _) = epics_listed();
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    );
    let first = pane_generation(&cmds);
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());

    answer_children(&mut model, EPIC, first, Err(server_error()));
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());
    let retry = pane_generation(&send(&mut model, Intent::RetryEpicChildren));
    assert!(!offered(&model));

    for (rows, capped) in [
        (Vec::new(), false),
        (vec![child("A-2", "new")], false),
        (children_of(ISSUE_CAP), false),
        (children_of(ISSUE_CAP), true),
    ] {
        let mut model = pane_open(rows, capped);
        assert!(offered(&model), "{capped}");
        assert!(!open_child(&mut model).is_empty());
    }
    answer_children(&mut model, EPIC, retry, Ok(gathered(Vec::new(), false)));
    assert!(offered(&model));
}

#[test]
fn a_refresh_behind_the_rows_keeps_the_action_even_when_it_fails() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    let again = refresh_children(&mut model);
    assert!(offered(&model));

    answer_children(&mut model, EPIC, again, Err(server_error()));

    assert!(offered(&model));
}

#[test]
fn a_pane_a_chip_opened_offers_nothing_until_the_epic_is_read() {
    let mut model = settled(&["A-2"]);
    let cmds = send(
        &mut model,
        Intent::OpenRowEpic {
            row: "A-2".to_owned(),
            epic: EPIC.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    answer_children(
        &mut model,
        EPIC,
        generation,
        Ok(gathered(Vec::new(), false)),
    );
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());

    model.update(Msg::EpicRead {
        epoch: model.epoch,
        key: EPIC.to_owned(),
        generation,
        result: Ok(detail(EPIC, "Checkout")),
    });

    assert!(offered(&model));
    assert!(!open_child(&mut model).is_empty());
    assert!(open_child(&mut model).is_empty(), "one dialog at a time");
}

#[test]
fn the_dialog_reads_the_types_then_every_screen_and_names_the_epic() {
    let mut model = pane_open(Vec::new(), false);

    let cmds = open_child(&mut model);
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadCreateTypes { .. }, Cmd::LoadLanding { .. }]
    ));
    let generation = generation(&cmds);
    let cmds = answer_types(&mut model, generation, vec![level_zero("Story")]);
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::LoadChildScreens { project, project_id, creatable, .. }]
            if project == "A" && project_id == "id-A" && creatable.len() == 1
    ));
    assert_eq!(view(&model).types, vec![]);
    assert!(view(&model).loading);
    screens(
        &mut model,
        generation,
        vec![("Story", vec![parent_field(false)])],
    );

    let dialog = view(&model);
    assert_eq!(dialog.types.len(), 1);
    assert!(dialog.types[0].selected);
    assert_eq!(dialog.heading, "Alpha › New child issue");
    assert!(!dialog.loading);
    let field = &dialog.fields.unwrap().rows[0];
    assert_eq!(field.name, "Epic");
    assert!(matches!(
        &field.control,
        crate::snapshot::FieldControl::Epic { key, summary }
            if key == EPIC && summary == "Checkout"
    ));
}

#[test]
fn a_failed_screen_read_retries_every_screen_and_a_failed_types_read_the_types() {
    let mut model = pane_open(Vec::new(), false);
    let generation = generation(&open_child(&mut model));
    model.update(Msg::CreateTypesLoaded {
        epoch: model.epoch,
        generation,
        result: Err(server_error()),
    });
    assert!(view(&model).load_error.is_some());
    let cmds = send(&mut model, Intent::RetryCreateRead);
    assert!(matches!(cmds.as_slice(), [Cmd::LoadCreateTypes { .. }]));
    answer_types(&mut model, generation, vec![level_zero("Story")]);

    model.update(Msg::ChildScreensLoaded {
        epoch: model.epoch,
        generation,
        result: Err(server_error()),
    });
    assert!(view(&model).load_error.is_some());
    assert_eq!(view(&model).submit, Submit::Unavailable);
    typed(&mut model, "Kept", "");
    let cmds = send(&mut model, Intent::RetryCreateRead);

    assert!(matches!(cmds.as_slice(), [Cmd::LoadChildScreens { .. }]));
    assert!(view(&model).loading && view(&model).load_error.is_none());
}

#[test]
fn a_switch_that_finds_parent_gone_drops_the_type_and_reads_the_next_one() {
    let mut model = pane_open(Vec::new(), false);
    let generation = generation(&open_child(&mut model));
    answer_types(&mut model, generation, vec![level_zero("Bug")]);
    screens(
        &mut model,
        generation,
        vec![
            ("Bug", vec![parent_field(false)]),
            ("Story", vec![parent_field(false)]),
        ],
    );
    let without = || vec![create_field("priority", "Priority", false)];
    let (_, read) = read_of(&send(
        &mut model,
        Intent::ChooseCreateType {
            id: "Story".to_owned(),
        },
    ));

    let cmds = model.update(Msg::CreateFieldsLoaded {
        epoch: model.epoch,
        generation,
        read,
        result: Ok(without()),
    });

    let (type_id, read) = read_of(&cmds);
    assert_eq!(type_id, "Bug");
    assert_eq!(view(&model).types.len(), 1);
    let cmds = model.update(Msg::CreateFieldsLoaded {
        epoch: model.epoch,
        generation,
        read,
        result: Ok(without()),
    });
    assert_eq!(cmds.len(), 0);
    assert!(view(&model).none.is_some());
    assert!(submit(&mut model).is_empty());
}

#[test]
fn a_confirmed_child_is_read_once_and_nothing_moves_until_it_answers() {
    let mut model = pane_open(vec![child("A-2", "new")], false);

    let cmds = confirm(&mut model);

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadNewRow { project, key, of: NewRow::Child { epic }, .. }, Cmd::StartTimer { .. }]
            if project == "A" && key == CHILD && epic == EPIC
    ));
    assert_eq!(section_keys(&model), ["A-2"]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));
    let toast = model.snapshot().message.unwrap();
    assert_eq!(toast.text, "Created A-9.");
    assert_eq!(
        toast.open,
        Some(Opens::Child {
            project: "A".to_owned(),
            view: ViewKind::Epics,
            epic: EPIC.to_owned(),
            key: CHILD.to_owned(),
        })
    );
    let back = main(&model).create_return.unwrap();
    assert_eq!(back.opener.as_deref(), Some("epic-new-child"));
    assert_eq!(back.created, None);
}

#[test]
fn the_row_read_places_the_child_once_and_counts_it_in_section_and_row() {
    let mut model = pane_open(
        vec![child("A-2", "indeterminate"), child("A-3", "done")],
        false,
    );
    confirm(&mut model);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));
    row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(section_keys(&model), ["A-2", CHILD, "A-3"]);
    assert_eq!(section_progress(&model), Some(counted(1, 1, 3)));
    assert_eq!(progress_of(&model, EPIC), counted(1, 1, 3));
}

#[test]
fn a_first_child_replaces_the_empty_text_and_the_empty_track() {
    let mut model = pane_open(Vec::new(), false);
    assert_eq!(progress_of(&model, EPIC), ProgressView::NoIssues);
    confirm(&mut model);

    row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(section_keys(&model), [CHILD]);
    assert_eq!(section_progress(&model), Some(counted(0, 0, 1)));
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));
}

#[test]
fn a_capped_section_adds_no_row_and_keeps_count_unavailable() {
    let mut model = pane_open(children_of(ISSUE_CAP), true);
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
    confirm(&mut model);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(section_keys(&model).len(), ISSUE_CAP);
    assert!(!section_keys(&model).contains(&CHILD.to_owned()));
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
}

#[test]
fn a_section_at_exactly_the_cap_reads_its_children_again_and_shows_the_answer() {
    let mut model = pane_open(children_of(ISSUE_CAP), false);
    confirm(&mut model);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert!(
        matches!(cmds.as_slice(), [Cmd::LoadChildren { .. }]),
        "{}",
        cmds.len()
    );
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, ISSUE_CAP));
    answer_children(
        &mut model,
        EPIC,
        pane_generation(&cmds),
        Ok(gathered(children_of(ISSUE_CAP), true)),
    );
    assert_eq!(section_progress(&model), None);
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
}

#[test]
fn an_older_children_answer_never_drops_the_confirmed_child() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    let older = refresh_children(&mut model);
    confirm(&mut model);
    row_read(&mut model, Ok(child(CHILD, "new")));

    answer_children(
        &mut model,
        EPIC,
        older,
        Ok(gathered(vec![child("A-2", "new")], false)),
    );

    assert_eq!(section_keys(&model), ["A-2", CHILD]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 2));
}

#[test]
fn a_progress_answer_asked_before_the_create_never_drops_or_doubles_the_child() {
    for answered_before_the_row_read in [true, false] {
        for older_rows in [
            vec![child("A-2", "new")],
            vec![child("A-2", "new"), child(CHILD, "new")],
        ] {
            let (mut model, older) = epics_listed();
            let cmds = send(
                &mut model,
                Intent::SelectEpic {
                    key: EPIC.to_owned(),
                },
            );
            answer_children(
                &mut model,
                EPIC,
                pane_generation(&cmds),
                Ok(gathered(vec![child("A-2", "new")], false)),
            );
            confirm(&mut model);
            send(
                &mut model,
                Intent::SelectEpic {
                    key: "A-2".to_owned(),
                },
            );

            if answered_before_the_row_read {
                answer_progress(&mut model, &older, older_rows.clone());
                row_read(&mut model, Ok(child(CHILD, "new")));
            } else {
                row_read(&mut model, Ok(child(CHILD, "new")));
                answer_progress(&mut model, &older, older_rows.clone());
            }

            assert_eq!(
                progress_of(&model, EPIC),
                counted(0, 0, 2),
                "{answered_before_the_row_read} {}",
                older_rows.len()
            );
        }
    }
}

fn answer_progress_capped(model: &mut AppModel, query: &(u64, u64, Vec<String>)) -> Vec<Cmd> {
    model.update(Msg::ProgressCounted {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: query.0,
        serial: query.1,
        result: Ok(gathered(Vec::new(), true)),
    })
}

#[test]
fn a_capped_answer_for_a_batch_the_create_narrowed_asks_the_other_epic_alone() {
    for narrowed_at_the_row_read in [false, true] {
        let (mut model, first) = epics_listed();
        let cmds = send(
            &mut model,
            Intent::SelectEpic {
                key: EPIC.to_owned(),
            },
        );
        answer_children(
            &mut model,
            EPIC,
            pane_generation(&cmds),
            Ok(gathered(Vec::new(), false)),
        );
        confirm(&mut model);
        let batch = if narrowed_at_the_row_read {
            answer_progress(&mut model, &first, Vec::new());
            let load = load_of(&send(&mut model, Intent::Refresh)).unwrap();
            let cmds = model.update(Msg::EpicsOpened {
                epoch: model.epoch,
                project: "A".to_owned(),
                generation: load,
                result: Ok(listing(
                    vec![
                        row_with(EPIC, "Checkout", "To Do"),
                        row_with("A-2", "Other", "To Do"),
                    ],
                    false,
                )),
            });
            row_read(&mut model, Ok(child(CHILD, "new")));
            query_of(&cmds)
        } else {
            first
        };
        assert_eq!(batch.2, [EPIC, "A-2"], "{narrowed_at_the_row_read}");

        let cmds = answer_progress_capped(&mut model, &batch);

        assert_eq!(
            queried(&cmds),
            [vec!["A-2".to_owned()]],
            "{narrowed_at_the_row_read}"
        );
        assert_ne!(
            progress_of(&model, "A-2"),
            ProgressView::CountUnavailable,
            "{narrowed_at_the_row_read}"
        );
        answer_progress_capped(&mut model, &query_of(&cmds));
        assert_eq!(progress_of(&model, "A-2"), ProgressView::CountUnavailable);
    }
}

#[test]
fn a_progress_answer_for_the_epic_the_pane_shows_agrees_with_the_section() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    row_read(&mut model, Ok(child(CHILD, "new")));
    let load = load_of(&send(&mut model, Intent::Refresh)).unwrap();
    let cmds = model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: load,
        result: Ok(listing(vec![row_with(EPIC, "Checkout", "To Do")], false)),
    });

    answer_progress(&mut model, &query_of(&cmds), vec![child("A-2", "new")]);

    assert_eq!(section_keys(&model), ["A-2", CHILD]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 2));
}

#[test]
fn a_left_pane_loading_its_children_again_holds_the_child_for_the_answer() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    );
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    );

    row_read(&mut model, Ok(child(CHILD, "new")));
    answer_children(
        &mut model,
        EPIC,
        pane_generation(&cmds),
        Ok(gathered(vec![child("A-2", "new")], false)),
    );

    assert_eq!(section_keys(&model), ["A-2", CHILD]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 2));
}

#[test]
fn a_cached_row_at_the_cap_becomes_uncountable_after_the_pane_left() {
    let mut model = pane_open(children_of(ISSUE_CAP), false);
    confirm(&mut model);
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    );

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(progress_of(&model, EPIC), ProgressView::CountUnavailable);
}

#[test]
fn a_left_pane_counts_the_child_on_the_cached_row_and_asks_the_progress_again() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    );

    let cmds = row_read(&mut model, Ok(child(CHILD, "indeterminate")));

    assert_eq!(progress_of(&model, EPIC), counted(0, 1, 2));
    assert_eq!(queried(&cmds), [vec![EPIC.to_owned()]]);
    let query = query_of(&cmds);
    answer_progress(
        &mut model,
        &query,
        vec![child("A-2", "new"), child(CHILD, "indeterminate")],
    );
    assert_eq!(progress_of(&model, EPIC), counted(0, 1, 2));
}

fn chip_create_then_epics_view() -> (AppModel, (u64, u64, Vec<String>)) {
    let mut model = settled(&["A-2"]);
    let cmds = send(
        &mut model,
        Intent::OpenRowEpic {
            row: "A-2".to_owned(),
            epic: EPIC.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    answer_children(
        &mut model,
        EPIC,
        generation,
        Ok(gathered(Vec::new(), false)),
    );
    model.update(Msg::EpicRead {
        epoch: model.epoch,
        key: EPIC.to_owned(),
        generation,
        result: Ok(detail(EPIC, "Checkout")),
    });
    confirm(&mut model);
    let load = load_of(&send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Epics,
        },
    ))
    .unwrap();
    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    let cmds = model.update(Msg::EpicsOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: load,
        result: Ok(listing(vec![row_with(EPIC, "Checkout", "To Do")], false)),
    });
    let query = query_of(&cmds);
    (model, query)
}

#[test]
fn a_row_still_loading_at_the_row_read_asks_its_progress_again() {
    let (mut model, older) = chip_create_then_epics_view();
    assert_eq!(progress_of(&model, EPIC), ProgressView::Loading);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));
    answer_progress(&mut model, &older, Vec::new());

    assert_eq!(progress_of(&model, EPIC), ProgressView::Loading);
    assert_eq!(queried(&cmds), [vec![EPIC.to_owned()]]);
    answer_progress(&mut model, &query_of(&cmds), vec![child(CHILD, "new")]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));
}

#[test]
fn a_failed_row_keeps_its_failure_after_the_row_read() {
    let (mut model, query) = chip_create_then_epics_view();
    model.update(Msg::ProgressCounted {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: query.0,
        serial: query.1,
        result: Err(server_error()),
    });

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(progress_of(&model, EPIC), ProgressView::Failed);
}

#[test]
fn open_on_a_child_created_from_a_chip_pane_shows_it_in_the_issues_view() {
    let mut model = settled(&["A-2"]);
    let cmds = send(
        &mut model,
        Intent::OpenRowEpic {
            row: "A-2".to_owned(),
            epic: EPIC.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    answer_children(
        &mut model,
        EPIC,
        generation,
        Ok(gathered(Vec::new(), false)),
    );
    model.update(Msg::EpicRead {
        epoch: model.epoch,
        key: EPIC.to_owned(),
        generation,
        result: Ok(detail(EPIC, "Checkout")),
    });
    confirm(&mut model);

    send(
        &mut model,
        Intent::OpenCreatedChild {
            project: "A".to_owned(),
            view: ViewKind::Issues,
            epic: EPIC.to_owned(),
            key: CHILD.to_owned(),
        },
    );

    assert_eq!(main(&model).view, ViewKind::Issues);
    assert_eq!(main(&model).pane.unwrap().key, CHILD);
    assert!(main(&model).epic_pane.is_none());
}

#[test]
fn a_failed_row_read_asks_the_children_and_the_progress_again() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);

    let cmds = row_read(&mut model, Err(server_error()));

    assert_eq!(queried(&cmds), [vec![EPIC.to_owned()]]);
    assert_eq!(section_keys(&model), ["A-2"]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));
    answer_children(
        &mut model,
        EPIC,
        pane_generation(&cmds),
        Ok(gathered(
            vec![child("A-2", "new"), child(CHILD, "new")],
            false,
        )),
    );
    assert_eq!(section_keys(&model), ["A-2", CHILD]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 2));
}

#[test]
fn a_loading_row_still_settles_when_the_row_read_fails() {
    let (mut model, _) = chip_create_then_epics_view();
    send(
        &mut model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    );
    assert_eq!(main(&model).epic_pane.unwrap().key, EPIC);
    assert_eq!(progress_of(&model, EPIC), ProgressView::Loading);

    let cmds = row_read(&mut model, Err(server_error()));
    answer_children(
        &mut model,
        EPIC,
        pane_generation(&cmds),
        Err(server_error()),
    );

    assert_eq!(queried(&cmds), [vec![EPIC.to_owned()]]);
    let query = query_of(&cmds);
    model.update(Msg::ProgressCounted {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: query.0,
        serial: query.1,
        result: Err(server_error()),
    });
    assert_eq!(progress_of(&model, EPIC), ProgressView::Failed);
}

#[test]
fn a_failed_row_read_after_the_pane_left_asks_the_progress_alone() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    );

    let cmds = row_read(&mut model, Err(server_error()));

    assert_eq!(queried(&cmds), [vec![EPIC.to_owned()]]);
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::LoadChildren { .. }))
    );
}

#[test]
fn a_row_read_for_a_project_not_shown_changes_only_that_projects_list() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    select(&mut model, "B");

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(epics_view(&model).project_key, "B");
    select(&mut model, "A");
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 2));
}

#[test]
fn open_returns_to_where_the_create_came_from_and_shows_the_child_in_the_pane() {
    for wander in ["another epic", "issues", "another project"] {
        let mut model = pane_open(Vec::new(), false);
        confirm(&mut model);
        match wander {
            "another epic" => {
                send(
                    &mut model,
                    Intent::SelectEpic {
                        key: "A-2".to_owned(),
                    },
                );
            }
            "issues" => {
                send(
                    &mut model,
                    Intent::ShowView {
                        view: ViewKind::Issues,
                    },
                );
            }
            _ => select(&mut model, "B"),
        }

        let cmds = send(
            &mut model,
            Intent::OpenCreatedChild {
                project: "A".to_owned(),
                view: ViewKind::Epics,
                epic: EPIC.to_owned(),
                key: CHILD.to_owned(),
            },
        );

        assert_eq!(main(&model).view, ViewKind::Epics, "{wander}");
        assert_eq!(epics_view(&model).project_key, "A", "{wander}");
        assert_eq!(main(&model).pane.unwrap().key, CHILD, "{wander}");
        assert!(main(&model).epic_pane.is_none(), "{wander}");
        assert!(
            cmds.iter()
                .any(|cmd| matches!(cmd, Cmd::ReadIssue { key, .. } if key == CHILD))
        );
        assert!(model.snapshot().message.is_none(), "{wander}");
    }
}

#[test]
fn a_401_on_a_screen_read_ends_the_session() {
    let mut model = pane_open(Vec::new(), false);
    let generation = generation(&open_child(&mut model));

    model.update(Msg::ChildScreensLoaded {
        epoch: model.epoch,
        generation,
        result: Err(JiraError::status(401, Vec::new())),
    });

    assert!(matches!(model.snapshot().screen, Screen::SignIn(_)));
}

#[test]
fn a_refused_create_changes_no_section_count_or_row() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    let generation = ready_child(&mut model);
    typed(&mut model, "Checkout step", "");
    sent_create(&submit(&mut model));

    let cmds = refused(&mut model, generation, JiraError::status(429, Vec::new()));

    assert_eq!(cmds.len(), 0);
    assert_eq!(section_keys(&model), ["A-2"]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));
    assert!(view(&model).error.is_some());
}

#[test]
fn a_level_zero_type_named_epic_is_a_candidate_for_a_child() {
    let named = super::create::level("5", "Epic", Some(0), false);
    let saga = super::create::level("6", "Saga", Some(1), false);

    let candidates = levelled_types(&[named.clone(), saga], None, 0);

    assert_eq!(candidates, [named]);
}
