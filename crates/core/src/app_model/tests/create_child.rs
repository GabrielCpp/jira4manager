use jira_api::{CreateField, IssueRow, JiraError, ParentRef};

use super::create::{
    answer_types, created, generation, read_of, refused, sent_create, submit, typed, view,
};
use super::create_epic::{
    epics_view, failed_first_page, level_one, listing, load_answered, load_of, rows, typed_epics,
    types_read,
};
use super::members::under;
use super::{detail, kind, listed, main, select, send, server_error, settled};
use crate::app_model::{AppModel, Cmd, Gathered, Msg, NewRow};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    ChildrenView, EpicParts, Intent, ListEnd, ListEndView, ListId, Opens, ProgressView, Screen,
    Submit, ViewKind,
};
use crate::state::issue_list::IssueList;
use crate::state::paged_list::{Phase, RUN_PAGES};
use crate::test_rows::{create_field, parent_field, row_with};

pub(super) const EPIC: &str = "A-1";
const CHILD: &str = "A-9";

pub(super) fn child(key: &str, category: &str) -> IssueRow {
    let mut row = row_with(key, &format!("Summary of {key}"), category);
    row.fields.status = listed(category, category);
    row.fields.parent = Some(ParentRef {
        key: EPIC.to_owned(),
        fields: None,
    });
    row
}

pub(super) fn children_of(count: usize) -> Vec<IssueRow> {
    (0..count)
        .map(|at| child(&format!("A-{}", at + 100), "new"))
        .collect()
}

pub(super) fn gathered(rows: Vec<IssueRow>, capped: bool) -> Gathered {
    let mut list = IssueList::default();
    list.append_rows::<String>(rows, None, 0);
    Gathered { list, capped }
}

#[derive(Clone, Copy)]
pub(super) struct PageAsk {
    pub(super) generation: u64,
    pub(super) asked: u64,
}

pub(super) fn page_ask(cmds: &[Cmd]) -> PageAsk {
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::ListPage {
                list: ListId::Children,
                generation,
                asked,
                ..
            } => Some(PageAsk {
                generation: *generation,
                asked: *asked,
            }),
            _ => None,
        })
        .unwrap()
}

pub(super) fn pane_generation(cmds: &[Cmd]) -> u64 {
    page_ask(cmds).generation
}

pub(super) fn query_of(cmds: &[Cmd]) -> (u64, u64, Vec<String>) {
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

pub(super) fn queries_of(cmds: &[Cmd]) -> Vec<(u64, u64, Vec<String>)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::CountProgress {
                generation,
                serial,
                keys,
                ..
            } => Some((*generation, *serial, keys.clone())),
            _ => None,
        })
        .collect()
}

pub(super) fn queried(cmds: &[Cmd]) -> Vec<Vec<String>> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::CountProgress { keys, .. } => Some(keys.clone()),
            _ => None,
        })
        .collect()
}

fn children_token(model: &AppModel) -> Option<String> {
    let children = &model.epic_pane.as_ref()?.children;
    let list = children.restart.as_ref().unwrap_or(&children.shown);
    match &list.phase {
        Phase::Running { token, .. } => token.clone(),
        _ => None,
    }
}

fn children_page(
    model: &mut AppModel,
    ask: PageAsk,
    result: Result<(Vec<IssueRow>, Option<String>), JiraError>,
) -> Vec<Cmd> {
    let token = children_token(model);
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Children,
        generation: ask.generation,
        asked: ask.asked,
        token,
        result,
    })
}

pub(super) fn answer_children_asked(
    model: &mut AppModel,
    key: &str,
    ask: PageAsk,
    result: Result<Gathered, JiraError>,
) -> Vec<Cmd> {
    assert_eq!(
        model.epic_pane.as_ref().map(|pane| pane.key.as_str()),
        Some(key)
    );
    let capped = result.as_ref().is_ok_and(|gathered| gathered.capped);
    let first = result.map(|gathered| {
        let next = gathered.capped.then(|| "t0".to_owned());
        (gathered.list.rows().to_vec(), next)
    });
    let mut cmds = children_page(model, ask, first);
    if capped {
        for at in 1..RUN_PAGES {
            let next = Some(format!("t{at}"));
            cmds.extend(children_page(model, ask, Ok((Vec::new(), next))));
        }
    }
    cmds
}

pub(super) fn answer_children(
    model: &mut AppModel,
    key: &str,
    generation: u64,
    result: Result<Gathered, JiraError>,
) -> Vec<Cmd> {
    let ask = PageAsk {
        generation,
        asked: model.generation,
    };
    answer_children_asked(model, key, ask, result)
}

pub(super) fn answer_epic(model: &mut AppModel) {
    let generation = model.pane.as_ref().unwrap().generation;
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result: Ok(detail(EPIC, "Checkout")),
    });
}

fn chip_pane() -> AppModel {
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
    model
}

pub(super) fn answer_progress(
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

pub(super) fn epics_listed() -> (AppModel, (u64, u64, Vec<String>)) {
    let (mut model, generation) = typed_epics();
    let cmds = load_answered(
        &mut model,
        "A",
        generation,
        Ok(listing(
            vec![
                row_with(EPIC, "Checkout", "To Do"),
                row_with("A-2", "Other", "To Do"),
            ],
            false,
        )),
    );
    let query = query_of(&cmds);
    (model, query)
}

pub(super) fn selected(model: &mut AppModel) -> u64 {
    pane_generation(&send(
        model,
        Intent::SelectEpic {
            key: EPIC.to_owned(),
        },
    ))
}

pub(super) fn pane_open(section: Vec<IssueRow>, capped: bool) -> AppModel {
    pane_with(section.clone(), section, capped)
}

pub(super) fn pane_with(count: Vec<IssueRow>, section: Vec<IssueRow>, capped: bool) -> AppModel {
    let (mut model, query) = epics_listed();
    answer_progress(&mut model, &query, count);
    let generation = selected(&mut model);
    answer_children(&mut model, EPIC, generation, Ok(gathered(section, capped)));
    answer_epic(&mut model);
    model
}

pub(super) fn cut_off_epics(epic_rows: &[IssueRow]) -> AppModel {
    let (mut model, query) = epics_listed();
    let cmds = answer_progress_capped(&mut model, &query, Vec::new());
    for alone in queries_of(&cmds) {
        if alone.2 == [EPIC] {
            answer_progress_capped(&mut model, &alone, epic_rows.to_vec());
        } else {
            answer_progress(&mut model, &alone, Vec::new());
        }
    }
    model
}

pub(super) fn open_section(model: &mut AppModel, section: Vec<IssueRow>, capped: bool) {
    let generation = selected(model);
    answer_children(model, EPIC, generation, Ok(gathered(section, capped)));
    answer_epic(model);
}

pub(super) fn epic_parts(model: &AppModel) -> Option<EpicParts> {
    main(model).pane.and_then(|pane| pane.epic_parts)
}

pub(super) fn section(model: &AppModel) -> ChildrenView {
    epic_parts(model).unwrap().children.unwrap()
}

pub(super) fn section_keys(model: &AppModel) -> Vec<String> {
    match section(model) {
        ChildrenView::Listed { rows, .. } => rows.into_iter().map(|row| row.key).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn section_label(model: &AppModel) -> Option<String> {
    match section(model) {
        ChildrenView::Listed { label, .. } => Some(label),
        _ => None,
    }
}

pub(super) fn section_end(model: &AppModel) -> Option<ListEndView> {
    match section(model) {
        ChildrenView::Listed { end, .. } => end.map(|end| *end),
        _ => None,
    }
}

pub(super) fn section_progress(model: &AppModel) -> Option<ProgressView> {
    match section(model) {
        ChildrenView::Listed { progress, .. } => Some(progress),
        _ => None,
    }
}

pub(super) fn offered(model: &AppModel) -> bool {
    epic_parts(model).is_some_and(|parts| parts.child_actions)
}

pub(super) fn progress_of(model: &AppModel, key: &str) -> ProgressView {
    rows(model)
        .into_iter()
        .find(|row| row.key == key)
        .unwrap()
        .progress
}

pub(super) fn cut_off_count(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: crate::copy::progress_text(done, total, true),
        name: crate::copy::children_done(done, total, true),
    }
}

pub(super) fn counted(done: usize, in_progress: usize, total: usize) -> ProgressView {
    ProgressView::Counted {
        done,
        in_progress,
        total,
        text: crate::copy::progress_text(done, total, false),
        name: crate::copy::progress_label(done, in_progress, total),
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
            .map(|(id, fields)| (kind(id, id), fields))
            .collect()),
    });
}

fn ready_child(model: &mut AppModel) -> u64 {
    let cmds = open_child(model);
    let generation = generation(&cmds);
    answer_types(model, generation, vec![kind("Story", "Story")]);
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

pub(super) fn refresh_children(model: &mut AppModel) -> u64 {
    pane_generation(&send(model, Intent::Refresh))
}

pub(super) fn refresh_children_asked(model: &mut AppModel) -> PageAsk {
    page_ask(&send(model, Intent::Refresh))
}

pub(super) fn offering_sections() -> [(Vec<IssueRow>, bool); 4] {
    [
        (Vec::new(), false),
        (vec![child("A-3", "new")], false),
        (children_of(20), false),
        (children_of(20), true),
    ]
}

#[test]
fn new_child_issue_follows_what_the_section_shows() {
    let (mut model, _) = epics_listed();
    let first = selected(&mut model);
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());

    answer_children(&mut model, EPIC, first, Err(server_error()));
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());
    let retry = pane_generation(&send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Children,
        },
    ));
    assert!(!offered(&model));

    for (rows, capped) in offering_sections() {
        let mut model = pane_open(rows, capped);
        assert!(offered(&model), "{capped}");
        assert!(!open_child(&mut model).is_empty());
    }
    answer_children(&mut model, EPIC, retry, Ok(gathered(Vec::new(), false)));
    assert!(offered(&model));
}

#[test]
fn a_failed_first_page_of_the_children_reads_unavailable_with_try_again_and_no_rows() {
    let (mut model, _) = epics_listed();
    let generation = selected(&mut model);

    answer_children(&mut model, EPIC, generation, Err(server_error()));

    assert_eq!(
        section(&model),
        ChildrenView::Listed {
            label: copy::PROGRESS_UNAVAILABLE.to_owned(),
            progress: ProgressView::Failed,
            rows: Vec::new(),
            end: Some(Box::new(failed_first_page(
                ListId::Children,
                ListPlace::Children
            ))),
            added: None,
        }
    );
    let cmds = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Children,
        },
    );
    let again = pane_generation(&cmds);
    answer_children(&mut model, EPIC, again, Ok(gathered(children_of(2), false)));
    assert_eq!(section_keys(&model).len(), 2);
    assert_eq!(section_end(&model), None);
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
    let mut model = chip_pane();
    assert!(!offered(&model));
    assert!(open_child(&mut model).is_empty());

    answer_epic(&mut model);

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
    let cmds = answer_types(&mut model, generation, vec![kind("Story", "Story")]);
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
    answer_types(&mut model, generation, vec![kind("Story", "Story")]);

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
    answer_types(&mut model, generation, vec![kind("Bug", "Bug")]);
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
    assert_eq!(
        section_label(&model),
        Some(copy::children_label(1, 3, false))
    );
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
fn a_child_made_in_a_cut_off_section_joins_it_and_leaves_the_cut_off_count_of_its_row() {
    let mut model = cut_off_epics(&children_of(20));
    open_section(&mut model, children_of(20), true);
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
    assert_eq!(
        section_label(&model),
        Some(copy::children_label(0, 20, true))
    );
    confirm(&mut model);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(section_keys(&model).len(), 21);
    assert!(section_keys(&model).contains(&CHILD.to_owned()));
    assert_eq!(
        section_label(&model),
        Some(copy::children_label(0, 21, true))
    );
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
    assert_eq!(
        section_end(&model),
        Some(ListEndView {
            list: ListId::Children,
            end: ListEnd::More {
                line: copy::cut_off_line(21),
                name: copy::load_more_in(ListPlace::Children, 21),
                busy: false,
            },
        })
    );
}

#[test]
fn a_whole_section_lends_its_count_to_a_cut_off_row_and_a_made_child_counts_in_both() {
    let mut model = cut_off_epics(&children_of(20));
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
    open_section(&mut model, children_of(20), false);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 20));
    confirm(&mut model);

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(section_progress(&model), Some(counted(0, 0, 21)));
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 21));
    assert_eq!(
        section_label(&model),
        Some(copy::children_label(0, 21, false))
    );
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

fn answer_progress_capped(
    model: &mut AppModel,
    query: &(u64, u64, Vec<String>),
    rows: Vec<IssueRow>,
) -> Vec<Cmd> {
    model.update(Msg::ProgressCounted {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: query.0,
        serial: query.1,
        result: Ok(gathered(rows, true)),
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
            let cmds = load_answered(
                &mut model,
                "A",
                load,
                Ok(listing(
                    vec![
                        row_with(EPIC, "Checkout", "To Do"),
                        row_with("A-2", "Other", "To Do"),
                    ],
                    false,
                )),
            );
            row_read(&mut model, Ok(child(CHILD, "new")));
            query_of(&cmds)
        } else {
            first
        };
        assert_eq!(batch.2, [EPIC, "A-2"], "{narrowed_at_the_row_read}");

        let cmds = answer_progress_capped(&mut model, &batch, Vec::new());

        assert_eq!(
            queried(&cmds),
            [vec!["A-2".to_owned()]],
            "{narrowed_at_the_row_read}"
        );
        assert_ne!(
            progress_of(&model, "A-2"),
            cut_off_count(0, 0, 1),
            "{narrowed_at_the_row_read}"
        );
        let rows = vec![under("A-30", "new", Some("A-2"))];
        answer_progress_capped(&mut model, &query_of(&cmds), rows);
        assert_eq!(progress_of(&model, "A-2"), cut_off_count(0, 0, 1));
    }
}

#[test]
fn a_whole_children_restart_gives_its_count_to_a_row_a_progress_answer_counted_short() {
    let mut model = pane_open(vec![child("A-2", "new")], false);
    confirm(&mut model);
    row_read(&mut model, Ok(child(CHILD, "new")));
    let refresh = send(&mut model, Intent::Refresh);
    let cmds = load_answered(
        &mut model,
        "A",
        load_of(&refresh).unwrap(),
        Ok(listing(vec![row_with(EPIC, "Checkout", "To Do")], false)),
    );
    answer_progress(&mut model, &query_of(&cmds), vec![child("A-2", "new")]);
    assert_eq!(section_keys(&model), ["A-2", CHILD]);
    assert_eq!(progress_of(&model, EPIC), counted(0, 0, 1));

    answer_children(
        &mut model,
        EPIC,
        pane_generation(&refresh),
        Ok(gathered(
            vec![child("A-2", "new"), child(CHILD, "new")],
            false,
        )),
    );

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
fn a_cut_off_row_keeps_its_count_when_a_child_is_made_after_the_pane_left() {
    let mut model = cut_off_epics(&children_of(20));
    open_section(&mut model, children_of(20), true);
    confirm(&mut model);
    send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    );

    let cmds = row_read(&mut model, Ok(child(CHILD, "new")));

    assert_eq!(cmds.len(), 0);
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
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
    let mut model = chip_pane();
    answer_epic(&mut model);
    confirm(&mut model);
    let load = load_of(&send(
        &mut model,
        Intent::ShowView {
            view: ViewKind::Epics,
        },
    ))
    .unwrap();
    types_read(&mut model, "A", vec![level_one("10", "Epic")]);
    let cmds = load_answered(
        &mut model,
        "A",
        load,
        Ok(listing(vec![row_with(EPIC, "Checkout", "To Do")], false)),
    );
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
    let mut model = chip_pane();
    answer_epic(&mut model);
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
    assert!(epic_parts(&model).is_none());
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
    assert_eq!(main(&model).pane.unwrap().key, EPIC);
    assert!(epic_parts(&model).is_some());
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
    assert!(!cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Children,
            ..
        }
    )));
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
        assert!(epic_parts(&model).is_none(), "{wander}");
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
