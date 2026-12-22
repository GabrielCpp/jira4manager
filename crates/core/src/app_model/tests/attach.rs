use jira_api::{FieldError, IssueRow, IssueType, JiraError};

use super::create_child::{
    EPIC, answer_children, answer_children_asked, answer_progress, children_of, counted,
    cut_off_count, cut_off_epics, epic_parts, epics_listed, gathered, offered, offering_sections,
    open_section, pane_generation, pane_open, pane_with, progress_of, queried, query_of,
    refresh_children, refresh_children_asked, section, section_keys, section_progress, selected,
};
use super::create_epic::{listing as epics_answer, load_answered, load_of as epics_load};
use super::members::{OTHER, dimmed_epics, marked_epics, membership, toast, under};
use super::{send, server_error};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy::{self, ListPlace};
use crate::snapshot::{
    CandidatesView, ChildrenView, Intent, ListEnd, ListId, MessageKind, ProgressView, Screen,
};
use crate::test_rows::status;

pub(super) const LOOSE: &str = "A-12";
const MOVED: &str = "A-31";

fn target_rows() -> Vec<IssueRow> {
    vec![
        under("A-3", "done", Some(EPIC)),
        under("A-4", "indeterminate", Some(EPIC)),
        under("A-5", "new", Some(EPIC)),
    ]
}

fn other_rows() -> Vec<IssueRow> {
    vec![
        under("A-30", "new", Some(OTHER)),
        under(MOVED, "indeterminate", Some(OTHER)),
    ]
}

fn candidates() -> Vec<IssueRow> {
    vec![
        under(LOOSE, "new", None),
        under(MOVED, "indeterminate", Some(OTHER)),
    ]
}

fn opened_on(target: Vec<IssueRow>, others: Vec<IssueRow>) -> AppModel {
    let mut all = target.clone();
    all.extend(others);
    pane_with(all, target, false)
}

pub(super) fn opened() -> AppModel {
    opened_on(target_rows(), other_rows())
}

#[derive(Clone)]
struct Page {
    generation: u64,
    asked: u64,
    token: Option<String>,
}

fn asked_of(cmds: &[Cmd]) -> Option<Page> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::ListPage {
            list: ListId::AddExisting,
            generation,
            asked,
            token,
            ..
        } => Some(Page {
            generation: *generation,
            asked: *asked,
            token: token.clone(),
        }),
        _ => None,
    })
}

fn types_of(cmds: &[Cmd]) -> Option<u64> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::ReadCandidateTypes { serial, .. } => Some(*serial),
        _ => None,
    })
}

fn stops_of(cmds: &[Cmd]) -> usize {
    cmds.iter()
        .filter(|cmd| {
            matches!(
                cmd,
                Cmd::StopList {
                    list: ListId::AddExisting
                }
            )
        })
        .count()
}

fn answer_types(
    model: &mut AppModel,
    serial: u64,
    result: Result<Vec<String>, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::CandidateTypesRead {
        epoch: model.epoch,
        project: "A".to_owned(),
        serial,
        result,
    })
}

fn answer(
    model: &mut AppModel,
    ask: &Page,
    result: Result<(Vec<IssueRow>, Option<&str>), JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::AddExisting,
        generation: ask.generation,
        asked: ask.asked,
        token: ask.token.clone(),
        result: result.map(|(rows, next)| (rows, next.map(str::to_owned))),
    })
}

fn open_picker(model: &mut AppModel) -> Vec<Cmd> {
    send(model, Intent::OpenAttachPicker)
}

fn first_ask(model: &mut AppModel, cmds: Vec<Cmd>) -> Page {
    let cmds = match types_of(&cmds) {
        Some(serial) => answer_types(model, serial, Ok(vec!["1".to_owned()])),
        None => cmds,
    };
    asked_of(&cmds).expect("the first page is asked")
}

fn opened_picker(model: &mut AppModel) -> Page {
    let cmds = open_picker(model);
    first_ask(model, cmds)
}

pub(super) fn listing(model: &mut AppModel, rows: Vec<IssueRow>) {
    let ask = opened_picker(model);
    answer(model, &ask, Ok((rows, None)));
}

fn numbered(from: usize, count: usize) -> Vec<IssueRow> {
    (from..from + count)
        .map(|at| under(&format!("A-{at}"), "new", None))
        .collect()
}

fn next_ask(cmds: &[Cmd]) -> Page {
    asked_of(cmds).expect("a page is asked")
}

fn read_through(model: &mut AppModel, mut ask: Page, first: usize, pages: usize) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    for page in 0..pages {
        let token = format!("t{page}");
        cmds = answer(
            model,
            &ask,
            Ok((numbered(first + page * 100, 100), Some(&token))),
        );
        match asked_of(&cmds) {
            Some(next) => ask = next,
            None => break,
        }
    }
    cmds
}

fn picker(model: &AppModel) -> Option<CandidatesView> {
    epic_parts(model)
        .and_then(|parts| parts.picker)
        .map(|view| *view)
}

fn offered_keys(model: &AppModel) -> Vec<String> {
    picker(model).map_or_default(|view| view.rows.into_iter().map(|row| row.key).collect())
}

fn highlighted(model: &AppModel) -> Option<String> {
    picker(model)?
        .rows
        .into_iter()
        .find(|row| row.highlighted)
        .map(|row| row.key)
}

fn end_of(model: &AppModel) -> Option<ListEnd> {
    picker(model)?.end.map(|view| view.end)
}

fn count_of(model: &AppModel) -> String {
    picker(model).unwrap().count
}

fn press_end(model: &mut AppModel) -> Vec<Cmd> {
    send(
        model,
        Intent::LoadMore {
            list: ListId::AddExisting,
        },
    )
}

pub(super) fn choose(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::ChooseAttachRow {
            token: key.to_owned(),
        },
    )
}

pub(super) fn pick(model: &mut AppModel, key: &str) -> Vec<Cmd> {
    listing(model, candidates());
    choose(model, key)
}

fn attach_of(cmds: &[Cmd]) -> Option<(String, String)> {
    cmds.iter().find_map(|cmd| match cmd {
        Cmd::AttachChild { key, epic, .. } => Some((key.clone(), epic.clone())),
        _ => None,
    })
}

pub(super) fn edit_answered(
    model: &mut AppModel,
    key: &str,
    result: Result<(), JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::AttachSent {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

pub(super) fn read_answered(
    model: &mut AppModel,
    key: &str,
    result: Result<IssueRow, JiraError>,
) -> Vec<Cmd> {
    model.update(Msg::MembershipRead {
        epoch: model.epoch,
        key: key.to_owned(),
        result,
    })
}

fn confirm(model: &mut AppModel, key: &str, category: &str, parent: Option<&str>) -> Vec<Cmd> {
    edit_answered(model, key, Ok(()));
    read_answered(model, key, Ok(under(key, category, parent)))
}

fn marked(model: &AppModel) -> Vec<String> {
    match section(model) {
        ChildrenView::Listed { rows, .. } => rows
            .into_iter()
            .filter(|row| row.saving)
            .map(|row| row.key)
            .collect(),
        _ => Vec::new(),
    }
}

fn before() -> (Vec<String>, Option<ProgressView>, [ProgressView; 2]) {
    membership(&opened())
}

#[test]
fn add_existing_opens_a_picker_exactly_where_the_section_offers_it() {
    let (mut model, _) = epics_listed();
    let first = selected(&mut model);
    assert!(!offered(&model));
    assert!(send(&mut model, Intent::OpenAttachPicker).is_empty());
    answer_children(&mut model, EPIC, first, Err(server_error()));
    assert!(!offered(&model));
    assert!(send(&mut model, Intent::OpenAttachPicker).is_empty());
    assert!(picker(&model).is_none());

    for (rows, capped) in offering_sections() {
        let mut model = pane_open(rows, capped);
        assert!(offered(&model), "{capped}");
        assert!(picker(&model).is_none());
        open_picker(&mut model);
        assert!(picker(&model).is_some());
    }

    let mut model = opened();
    let again = refresh_children(&mut model);
    open_picker(&mut model);
    answer_children(&mut model, EPIC, again, Err(server_error()));
    assert!(offered(&model));
    assert!(picker(&model).is_some());
}

#[test]
fn the_first_page_is_awaited_then_fails_and_try_again_asks_it_again() {
    let mut model = opened();
    let first = opened_picker(&mut model);
    let view = picker(&model).unwrap();
    assert_eq!(view.dialog, "Add existing issues to Checkout");
    assert_eq!(view.title, copy::ADD_EXISTING_HEADING);
    assert_eq!(view.count, copy::LOADING);
    assert_eq!(end_of(&model), Some(ListEnd::Loading));
    assert_eq!((view.rows.len(), view.nothing), (0, None));
    assert!(press_end(&mut model).is_empty());

    answer(&mut model, &first, Err(JiraError::status(500, Vec::new())));
    let view = picker(&model).unwrap();
    assert_eq!(view.count, copy::NO_COUNT);
    assert_eq!(
        end_of(&model),
        Some(ListEnd::PageFailed {
            line: "0 shown. A page did not load.".to_owned(),
            name: copy::try_again_in(ListPlace::AddExisting, 0)
        })
    );

    let second = next_ask(&press_end(&mut model));
    assert_ne!(first.generation, second.generation);
    assert_eq!(count_of(&model), copy::LOADING);
    assert_eq!(end_of(&model), Some(ListEnd::Loading));
    answer(&mut model, &first, Ok((candidates(), None)));
    assert_eq!(
        end_of(&model),
        Some(ListEnd::Loading),
        "the older ask is dropped"
    );
    answer(&mut model, &second, Ok((candidates(), None)));
    assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    assert_eq!(count_of(&model), "2 issues");
    assert_eq!(end_of(&model), None);
}

#[test]
fn the_types_of_the_project_are_read_once_and_a_failed_read_is_a_failed_first_page() {
    let mut model = opened();
    let cmds = open_picker(&mut model);
    let Some(serial) = types_of(&cmds) else {
        return;
    };
    assert_eq!(count_of(&model), copy::LOADING);

    answer_types(&mut model, serial, Err(JiraError::Unreachable));

    assert_eq!(count_of(&model), copy::NO_COUNT);
    assert!(matches!(end_of(&model), Some(ListEnd::PageFailed { .. })));
    let again = types_of(&press_end(&mut model)).unwrap();
    assert_eq!(end_of(&model), Some(ListEnd::Loading));
    let cmds = answer_types(&mut model, again, Ok(vec!["1".to_owned()]));
    assert!(asked_of(&cmds).is_some());
    let cmds = open_picker(&mut model);
    assert_eq!(
        types_of(&cmds),
        None,
        "the types are cached for the project"
    );
    assert!(asked_of(&cmds).is_some());
}

#[test]
fn a_project_with_no_standard_type_offers_nothing_and_asks_for_no_page() {
    let mut model = opened();
    let cmds = open_picker(&mut model);
    let Some(serial) = types_of(&cmds) else {
        return;
    };

    let cmds = answer_types(&mut model, serial, Ok(Vec::new()));

    assert!(asked_of(&cmds).is_none());
    assert_eq!(
        picker(&model).unwrap().nothing.as_deref(),
        Some(copy::NO_OPEN_ISSUE_TO_ADD)
    );
    assert_eq!(count_of(&model), "0 issues");
    assert_eq!(end_of(&model), None);
}

#[test]
fn a_list_with_no_candidate_says_so_and_has_no_end() {
    for rows in [Vec::new(), vec![under("A-3", "new", Some(EPIC))]] {
        let mut model = opened();
        let ask = opened_picker(&mut model);

        answer(&mut model, &ask, Ok((rows, None)));

        let view = picker(&model).unwrap();
        assert_eq!(view.nothing.as_deref(), Some(copy::NO_OPEN_ISSUE_TO_ADD));
        assert_eq!(view.count, "0 issues");
        assert_eq!(view.end, None);
    }
}

#[test]
fn rows_are_one_list_in_key_order_and_the_arrows_stay_inside_it() {
    let mut model = opened();
    let mut rows = candidates();
    rows.push(under("A-100", "new", None));
    rows.push(under("A-9", "new", None));
    listing(&mut model, rows);

    let view = picker(&model).unwrap();

    let drawn: Vec<(&str, &str, Option<&str>)> = view
        .rows
        .iter()
        .map(|row| (row.key.as_str(), row.label.as_str(), row.from.as_deref()))
        .collect();
    assert_eq!(
        drawn,
        [
            ("A-9", "A-9 Summary of A-9", None),
            (LOOSE, "A-12 Summary of A-12", None),
            (MOVED, "A-31 Summary of A-31, in A-2", Some("A-2")),
            ("A-100", "A-100 Summary of A-100", None),
        ]
    );
    assert_eq!(highlighted(&model).as_deref(), Some("A-9"));
    for (down, expected) in [
        (true, LOOSE),
        (true, MOVED),
        (true, "A-100"),
        (true, "A-100"),
        (false, MOVED),
    ] {
        send(&mut model, Intent::MoveAttachHighlight { down });
        assert_eq!(highlighted(&model).as_deref(), Some(expected));
    }
    let cmds = send(&mut model, Intent::ChooseAttachHighlight);
    assert_eq!(attach_of(&cmds), Some((MOVED.to_owned(), EPIC.to_owned())));
}

#[test]
fn a_press_stops_at_a_thousand_candidates_and_the_next_one_reads_a_thousand_more() {
    let mut model = opened();
    let ask = opened_picker(&mut model);

    let cmds = read_through(&mut model, ask, 100, 10);

    assert!(asked_of(&cmds).is_none());
    assert_eq!(count_of(&model), "1,000+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "1,000 shown. Jira has more.".to_owned(),
            name: "Load more in Add existing: 1,000 shown, Jira has more".to_owned(),
            busy: false
        })
    );
    let ask = next_ask(&press_end(&mut model));
    assert_eq!(ask.token.as_deref(), Some("t9"));
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "1,000 shown. Jira has more.".to_owned(),
            name: copy::LOADING.to_owned(),
            busy: true
        })
    );
    assert!(press_end(&mut model).is_empty());
    let cmds = answer(&mut model, &ask, Ok((numbered(1100, 100), Some("t10"))));
    assert_eq!(count_of(&model), "1,100+ issues");
    assert!(asked_of(&cmds).is_some());
}

#[test]
fn exactly_a_thousand_ends_the_list_and_one_more_is_read_by_one_more_press() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    read_through(&mut model, ask, 100, 9);
    let last = asked_of(&model_asks(&mut model)).unwrap();
    answer(&mut model, &last, Ok((numbered(1000, 100), None)));
    assert_eq!(count_of(&model), "1,000 issues");
    assert_eq!(end_of(&model), None);
}

fn model_asks(model: &mut AppModel) -> Vec<Cmd> {
    let list = &model
        .epic_pane
        .as_ref()
        .unwrap()
        .picker
        .as_ref()
        .unwrap()
        .list;
    let kept = list.as_ref().unwrap();
    vec![Cmd::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::AddExisting,
        generation: kept.shown.generation,
        asked: model.generation,
        query: crate::app_model::PageQuery::Candidates(Box::new(kept.shown.query.clone())),
        token: Some("t8".to_owned()),
    }]
}

#[test]
fn rows_the_epic_holds_or_that_are_being_written_take_no_place_under_the_thousand() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    let mut page = numbered(100, 98);
    page.extend([
        under("A-900", "new", Some(EPIC)),
        under("A-901", "new", Some(EPIC)),
    ]);

    answer(&mut model, &ask, Ok((page, Some("t0"))));

    assert_eq!(offered_keys(&model).len(), 98);
    assert_eq!(count_of(&model), "98+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "98 shown. Jira has more.".to_owned(),
            name: copy::LOADING.to_owned(),
            busy: true
        })
    );
}

#[test]
fn a_page_over_the_thousand_keeps_the_rest_for_the_next_press() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    let cmds = read_through(&mut model, ask, 100, 9);
    let ask = asked_of(&cmds).unwrap();

    answer(&mut model, &ask, Ok((numbered(1000, 150), Some("t9"))));

    assert_eq!(offered_keys(&model).len(), 1000);
    let ask = next_ask(&press_end(&mut model));
    assert_eq!(offered_keys(&model).len(), 1050, "the kept rows land first");
    assert_eq!(ask.token.as_deref(), Some("t9"));
}

#[test]
fn a_later_page_that_fails_keeps_the_rows_and_try_again_reads_it_again() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    let cmds = answer(&mut model, &ask, Ok((numbered(100, 100), Some("t0"))));
    let second = next_ask(&cmds);

    answer(&mut model, &second, Err(JiraError::status(500, Vec::new())));

    assert_eq!(offered_keys(&model).len(), 100);
    assert_eq!(count_of(&model), "100+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::PageFailed {
            line: "100 shown. A page did not load.".to_owned(),
            name: copy::try_again_in(ListPlace::AddExisting, 100)
        })
    );
    let again = next_ask(&press_end(&mut model));
    assert_eq!(again.token.as_deref(), Some("t0"));
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "100 shown. Jira has more.".to_owned(),
            name: copy::LOADING.to_owned(),
            busy: true
        })
    );
    answer(&mut model, &again, Ok((numbered(200, 12), None)));
    assert_eq!(count_of(&model), "112 issues");
    assert_eq!(end_of(&model), None);
}

#[test]
fn a_pick_leaves_the_picker_open_one_row_shorter_and_the_next_press_never_returns_it() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    let cmds = read_through(&mut model, ask, 100, 10);
    assert!(asked_of(&cmds).is_none());
    assert_eq!(highlighted(&model).as_deref(), Some("A-100"));

    let cmds = choose(&mut model, "A-100");

    assert_eq!(
        attach_of(&cmds),
        Some(("A-100".to_owned(), EPIC.to_owned()))
    );
    assert!(picker(&model).is_some());
    assert_eq!(offered_keys(&model).len(), 999);
    assert_eq!(count_of(&model), "999+ issues");
    assert_eq!(highlighted(&model).as_deref(), Some("A-101"));
    assert!(matches!(
        end_of(&model),
        Some(ListEnd::More { line, .. }) if line == "999 shown. Jira has more."
    ));
    edit_answered(&mut model, "A-100", Ok(()));
    read_answered(&mut model, "A-100", Ok(under("A-100", "new", Some(EPIC))));
    assert_eq!(offered_keys(&model).len(), 999);
    let ask = next_ask(&press_end(&mut model));
    answer(&mut model, &ask, Ok((numbered(1100, 100), Some("t10"))));
    assert_eq!(count_of(&model), "1,099+ issues");
    let keys = offered_keys(&model);
    assert!(!keys.contains(&"A-100".to_owned()));
    let mut once = keys.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), keys.len());
}

#[test]
fn a_pick_of_the_last_candidate_leaves_nothing_to_add() {
    let mut model = opened();
    listing(&mut model, vec![under(LOOSE, "new", None)]);

    choose(&mut model, LOOSE);

    let view = picker(&model).unwrap();
    assert_eq!(view.nothing.as_deref(), Some(copy::NO_OPEN_ISSUE_TO_ADD));
    assert_eq!(view.count, "0 issues");
    assert_eq!(view.end, None);
}

#[test]
fn refresh_keeps_the_rows_and_the_end_until_the_first_page_of_the_new_answer_lands() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    read_through(&mut model, ask, 100, 10);

    let cmds = send(&mut model, Intent::Refresh);

    let again = next_ask(&cmds);
    assert_eq!(again.token, None);
    assert_eq!(offered_keys(&model).len(), 1000);
    assert_eq!(count_of(&model), "1,000+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "1,000 shown. Jira has more.".to_owned(),
            name: copy::LOADING.to_owned(),
            busy: true
        })
    );
    assert!(press_end(&mut model).is_empty());
    let landed = picker(&model).unwrap().landed;

    answer(&mut model, &again, Ok((numbered(7000, 100), Some("n0"))));

    let view = picker(&model).unwrap();
    assert_eq!(view.rows.len(), 100);
    assert_eq!(view.landed, landed + 1);
    assert_eq!(highlighted(&model).as_deref(), Some("A-7000"));
}

#[test]
fn refresh_from_a_whole_list_shows_no_end_and_from_a_failed_first_page_starts_over() {
    let mut model = opened();
    listing(&mut model, candidates());
    let cmds = send(&mut model, Intent::Refresh);
    assert!(asked_of(&cmds).is_some());
    assert_eq!(end_of(&model), None);
    assert_eq!(offered_keys(&model), [LOOSE, MOVED]);

    let mut model = opened();
    let ask = opened_picker(&mut model);
    answer(&mut model, &ask, Err(JiraError::status(500, Vec::new())));
    let cmds = send(&mut model, Intent::Refresh);
    assert!(asked_of(&cmds).is_some());
    assert_eq!(end_of(&model), Some(ListEnd::Loading));
    assert_eq!(count_of(&model), copy::LOADING);
}

#[test]
fn a_refresh_whose_first_page_fails_keeps_the_old_rows_and_try_again_reads_it_again() {
    let mut model = opened();
    listing(&mut model, candidates());
    let landed = picker(&model).unwrap().landed;
    let again = next_ask(&send(&mut model, Intent::Refresh));

    answer(&mut model, &again, Err(JiraError::status(500, Vec::new())));

    assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    assert_eq!(count_of(&model), "2+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::PageFailed {
            line: "2 shown. A page did not load.".to_owned(),
            name: copy::try_again_in(ListPlace::AddExisting, 2),
        })
    );
    assert_eq!(picker(&model).unwrap().landed, landed);
    let retry = next_ask(&press_end(&mut model));
    assert_eq!(retry.token, None);
    assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    answer(
        &mut model,
        &retry,
        Ok((vec![under("A-70", "new", None)], None)),
    );
    assert_eq!(offered_keys(&model), ["A-70"]);
    assert_eq!(end_of(&model), None);
    assert_eq!(count_of(&model), "1 issue");
}

#[test]
fn a_refresh_whose_first_page_fails_over_a_cut_off_list_keeps_every_row_it_held() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    read_through(&mut model, ask, 100, 10);
    let again = next_ask(&send(&mut model, Intent::Refresh));

    answer(&mut model, &again, Err(JiraError::status(500, Vec::new())));

    assert_eq!(offered_keys(&model).len(), 1000);
    assert_eq!(count_of(&model), "1,000+ issues");
    assert_eq!(
        end_of(&model),
        Some(ListEnd::PageFailed {
            line: "1,000 shown. A page did not load.".to_owned(),
            name: copy::try_again_in(ListPlace::AddExisting, 1_000),
        })
    );
    let retry = next_ask(&press_end(&mut model));
    assert_eq!(retry.token, None);
    let cmds = answer(&mut model, &retry, Ok((numbered(7000, 100), Some("n0"))));
    assert_eq!(offered_keys(&model).len(), 100);
    assert_eq!(
        end_of(&model),
        Some(ListEnd::More {
            line: "100 shown. Jira has more.".to_owned(),
            name: copy::LOADING.to_owned(),
            busy: true
        })
    );
    assert!(asked_of(&cmds).is_some());
}

#[test]
fn a_refresh_whose_first_page_fails_over_an_empty_list_reads_as_a_failed_first_page() {
    let mut model = opened();
    listing(&mut model, Vec::new());
    let again = next_ask(&send(&mut model, Intent::Refresh));

    answer(&mut model, &again, Err(JiraError::status(500, Vec::new())));

    assert_eq!(count_of(&model), copy::NO_COUNT);
    assert_eq!(picker(&model).unwrap().nothing, None);
    assert_eq!(
        end_of(&model),
        Some(ListEnd::PageFailed {
            line: "0 shown. A page did not load.".to_owned(),
            name: copy::try_again_in(ListPlace::AddExisting, 0),
        })
    );
}

#[test]
fn a_restart_over_pages_of_only_the_epics_own_children_leaves_the_old_rows_up() {
    let mut model = opened();
    listing(&mut model, candidates());
    let again = next_ask(&send(&mut model, Intent::Refresh));

    let cmds = answer(
        &mut model,
        &again,
        Ok((vec![under("A-3", "new", Some(EPIC))], Some("n0"))),
    );

    assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    let more = next_ask(&cmds);
    answer(
        &mut model,
        &more,
        Ok((vec![under("A-70", "new", None)], None)),
    );
    assert_eq!(offered_keys(&model), ["A-70"]);
}

#[test]
fn a_pick_during_a_restart_is_left_out_of_the_new_answer() {
    let mut model = opened();
    listing(&mut model, candidates());
    let again = next_ask(&send(&mut model, Intent::Refresh));
    choose(&mut model, LOOSE);

    answer(&mut model, &again, Ok((candidates(), None)));

    assert_eq!(offered_keys(&model), [MOVED]);
    edit_answered(&mut model, LOOSE, Err(server_error()));
    assert_eq!(
        offered_keys(&model),
        [LOOSE, MOVED],
        "a refused pick is offered again"
    );
}

#[test]
fn a_refused_pick_before_the_first_page_lands_does_not_make_the_restart_land_early() {
    let mut model = opened();
    listing(&mut model, candidates());
    let again = next_ask(&send(&mut model, Intent::Refresh));
    choose(&mut model, LOOSE);
    edit_answered(&mut model, LOOSE, Err(server_error()));

    let cmds = answer(
        &mut model,
        &again,
        Ok((vec![under("A-3", "new", Some(EPIC))], Some("n0"))),
    );

    assert_eq!(
        offered_keys(&model),
        [LOOSE, MOVED],
        "the old rows stay until a page of the new answer holds a candidate"
    );
    let more = next_ask(&cmds);
    answer(
        &mut model,
        &more,
        Ok((vec![under("A-70", "new", None)], None)),
    );
    assert_eq!(offered_keys(&model), ["A-70"]);
}

#[test]
fn closing_the_picker_stops_its_read_and_drops_what_was_in_flight() {
    let mut model = opened();
    let ask = opened_picker(&mut model);

    let cmds = send(&mut model, Intent::CloseAttachPicker);

    assert_eq!(stops_of(&cmds), 1);
    assert!(picker(&model).is_none());
    assert!(answer(&mut model, &ask, Ok((candidates(), None))).is_empty());
    assert!(picker(&model).is_none());
    assert_eq!(membership(&model), before());
    assert!(choose(&mut model, LOOSE).is_empty());
    let again = opened_picker(&mut model);
    assert_ne!(again.generation, ask.generation);
}

#[test]
fn a_sub_task_or_a_type_outside_the_search_is_never_sent() {
    let mut subtask = under("A-40", "new", None);
    subtask.fields.issuetype = Some(IssueType {
        id: "1".to_owned(),
        name: "Sub-task".to_owned(),
        hierarchy_level: Some(-1),
        subtask: true,
    });
    let mut story = under("A-41", "new", None);
    story.fields.issuetype = Some(super::kind("77", "Story"));
    let mut model = opened();
    listing(&mut model, vec![subtask, story, under("B-1", "new", None)]);

    for key in ["A-40", "A-41", "B-1"] {
        assert!(choose(&mut model, key).is_empty(), "{key}");
    }
    assert_eq!(membership(&model), before());
}

#[test]
fn a_pick_moves_the_issue_at_once_and_marks_it_and_both_epics() {
    let mut model = opened();

    let cmds = pick(&mut model, MOVED);

    assert_eq!(attach_of(&cmds), Some((MOVED.to_owned(), EPIC.to_owned())));
    assert_eq!(cmds.len(), 1);
    assert!(picker(&model).is_some());
    assert_eq!(
        membership(&model),
        (
            ["A-4", MOVED, "A-5", "A-3"].map(str::to_owned).to_vec(),
            Some(counted(1, 2, 4)),
            [counted(1, 2, 4), counted(0, 0, 1)],
        )
    );
    assert_eq!(marked(&model), [MOVED]);
    assert_eq!(marked_epics(&model), [EPIC, OTHER]);
    assert_eq!(dimmed_epics(&model), Vec::<String>::new());
    assert!(toast(&model).is_none());
}

#[test]
fn the_toast_waits_for_the_read_back_and_the_counts_are_read_again() {
    let mut model = opened();
    pick(&mut model, LOOSE);

    let cmds = edit_answered(&mut model, LOOSE, Ok(()));

    assert!(matches!(cmds.as_slice(), [Cmd::ReadMembership { key, .. }] if key == LOOSE));
    assert!(toast(&model).is_none());
    assert_eq!(marked(&model), [LOOSE]);

    let cmds = read_answered(&mut model, LOOSE, Ok(under(LOOSE, "new", Some(EPIC))));

    assert_eq!(
        toast(&model),
        Some(("A-12 added to A-1".to_owned(), MessageKind::Confirmation))
    );
    assert_eq!(queried(&cmds), [[EPIC, OTHER]]);
    assert!(!cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Children,
            ..
        }
    )));
    assert_eq!(marked(&model), Vec::<String>::new());
    assert_eq!(marked_epics(&model), Vec::<String>::new());
    assert_eq!(section_progress(&model), Some(counted(1, 1, 4)));
}

#[test]
fn each_category_counts_as_the_epic_counts_it_and_the_read_status_wins() {
    for (category, expected) in [
        ("new", counted(0, 0, 1)),
        ("indeterminate", counted(0, 1, 1)),
        ("done", counted(1, 0, 1)),
        ("mystery", counted(0, 0, 1)),
        ("", counted(0, 0, 1)),
    ] {
        let mut candidate = under(LOOSE, "new", None);
        candidate.fields.status = if category.is_empty() {
            status("Parked")
        } else {
            super::listed(category, category)
        };
        let mut model = opened_on(Vec::new(), Vec::new());
        listing(&mut model, vec![candidate]);

        choose(&mut model, LOOSE);

        assert_eq!(section_keys(&model), [LOOSE], "{category:?}");
        assert_eq!(
            section_progress(&model),
            Some(expected.clone()),
            "{category:?}"
        );
        assert_eq!(progress_of(&model, EPIC), expected, "{category:?}");
    }

    let mut model = opened_on(Vec::new(), Vec::new());
    listing(&mut model, vec![under(LOOSE, "new", None)]);
    choose(&mut model, LOOSE);
    confirm(&mut model, LOOSE, "done", Some(EPIC));
    assert_eq!(section_progress(&model), Some(counted(1, 0, 1)));
    assert_eq!(progress_of(&model, EPIC), counted(1, 0, 1));
}

#[test]
fn a_read_back_naming_another_epic_moves_the_issue_there_without_a_toast() {
    for parent in [Some(OTHER), None] {
        let mut model = opened();
        pick(&mut model, MOVED);

        confirm(&mut model, MOVED, "indeterminate", parent);

        assert!(toast(&model).is_none(), "{parent:?}");
        assert_eq!(
            section_progress(&model),
            Some(counted(1, 1, 3)),
            "{parent:?}"
        );
        let other = if parent.is_some() {
            counted(0, 1, 2)
        } else {
            counted(0, 0, 1)
        };
        assert_eq!(progress_of(&model, OTHER), other, "{parent:?}");
        assert_eq!(marked_epics(&model), Vec::<String>::new());
    }
}

#[test]
fn a_failed_read_back_keeps_the_issue_and_says_jira_did_not_confirm_it() {
    for (error, status) in [
        (server_error(), "503"),
        (JiraError::rate_limited(None), "429"),
        (JiraError::Unreachable, "no response from Jira"),
    ] {
        let mut model = opened();
        pick(&mut model, MOVED);
        edit_answered(&mut model, MOVED, Ok(()));

        let cmds = read_answered(&mut model, MOVED, Err(error));

        assert_eq!(
            toast(&model),
            Some((
                format!(
                    "A-31 added to A-1, but Jira did not confirm it: {status}. Refresh to check."
                ),
                MessageKind::Failure
            ))
        );
        assert_eq!(section_progress(&model), Some(counted(1, 2, 4)));
        assert_eq!(progress_of(&model, OTHER), counted(0, 0, 1));
        assert_eq!(marked(&model), Vec::<String>::new());
        assert_eq!(queried(&cmds), [[EPIC, OTHER]]);
    }
}

#[test]
fn a_refusal_puts_both_epics_back_and_reads_nothing() {
    for key in [LOOSE, MOVED] {
        let mut model = opened();
        pick(&mut model, key);

        let cmds = edit_answered(&mut model, key, Err(JiraError::status(403, Vec::new())));

        assert!(matches!(cmds.as_slice(), [Cmd::StartTimer { .. }]), "{key}");
        assert_eq!(membership(&model), before(), "{key}");
        assert_eq!(marked_epics(&model), Vec::<String>::new());
        assert_eq!(
            toast(&model),
            Some((
                format!("Couldn't add {key} to A-1: Jira answered 403. Your change was undone."),
                MessageKind::Failure
            ))
        );
        listing(&mut model, candidates());
        assert_eq!(offered_keys(&model), [LOOSE, MOVED]);
    }
}

#[test]
fn an_only_child_leaves_its_epic_empty_and_a_refusal_gives_it_back() {
    let only = vec![under(MOVED, "indeterminate", Some(OTHER))];
    let mut model = opened_on(Vec::new(), only);
    pick(&mut model, MOVED);
    assert_eq!(progress_of(&model, OTHER), ProgressView::NoIssues);

    edit_answered(&mut model, MOVED, Err(server_error()));

    assert_eq!(
        section(&model),
        ChildrenView::Empty(copy::NO_CHILDREN.to_owned())
    );
    assert_eq!(progress_of(&model, EPIC), ProgressView::NoIssues);
    assert_eq!(progress_of(&model, OTHER), counted(0, 1, 1));
}

#[test]
fn the_refusal_names_jiras_words_or_its_status() {
    let fields = vec![
        FieldError {
            id: "summary".to_owned(),
            text: "Summary is odd.".to_owned(),
        },
        FieldError {
            id: "parent".to_owned(),
            text: "Issue does not exist.".to_owned(),
        },
    ];
    for (error, reason) in [
        (
            JiraError::Status {
                code: 400,
                messages: vec!["Try later.".to_owned()],
                fields,
            },
            "Issue does not exist.; Try later.; summary: Summary is odd",
        ),
        (JiraError::status(400, Vec::new()), "Jira answered 400"),
        (
            JiraError::status(500, vec!["Boom".to_owned()]),
            "Jira answered 500",
        ),
        (JiraError::rate_limited(None), "Jira answered 429"),
        (JiraError::Unreachable, "no response from Jira"),
    ] {
        let mut model = opened();
        pick(&mut model, LOOSE);

        edit_answered(&mut model, LOOSE, Err(error));

        assert_eq!(
            toast(&model).unwrap().0,
            format!("Couldn't add A-12 to A-1: {reason}. Your change was undone.")
        );
    }
}

#[test]
fn an_issue_in_flight_is_left_out_of_the_next_picker() {
    let mut model = opened();
    pick(&mut model, LOOSE);

    listing(&mut model, candidates());

    assert_eq!(offered_keys(&model), [MOVED]);
    assert!(attach_of(&choose(&mut model, MOVED)).is_some());
    edit_answered(&mut model, MOVED, Err(server_error()));
    assert_eq!(marked(&model), [LOOSE]);
    assert_eq!(section_progress(&model), Some(counted(1, 1, 4)));
}

#[test]
fn answers_asked_before_jira_took_the_edit_show_the_issue_once_in_its_new_epic() {
    for former_counted in [true, false] {
        let mut model = opened();
        let again = refresh_children_asked(&mut model);
        pick(&mut model, LOOSE);
        let asked = confirm(&mut model, LOOSE, "new", Some(EPIC));
        let held = membership(&model);
        pick(&mut model, MOVED);
        let moved = membership(&model);
        let mut section_rows = target_rows();
        section_rows.push(under(LOOSE, "new", Some(EPIC)));

        answer_children_asked(
            &mut model,
            EPIC,
            again,
            Ok(gathered(section_rows.clone(), false)),
        );
        assert_eq!(membership(&model), moved, "{former_counted}");

        let mut counted_rows = section_rows;
        counted_rows.push(other_rows()[0].clone());
        if former_counted {
            counted_rows.push(other_rows()[1].clone());
        }
        answer_progress(&mut model, &query_of(&asked), counted_rows);
        assert_eq!(membership(&model), moved, "{former_counted}");

        edit_answered(&mut model, MOVED, Err(server_error()));
        assert_eq!(membership(&model), held, "{former_counted}");
    }
}

#[test]
fn a_late_attach_lands_on_the_cached_counts_while_another_epic_is_shown() {
    let mut model = opened();
    let ask = opened_picker(&mut model);
    send(&mut model, Intent::CloseAttachPicker);
    answer(&mut model, &ask, Ok((candidates(), None)));
    assert!(picker(&model).is_none());
    pick(&mut model, MOVED);
    let cmds = send(
        &mut model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
    let generation = pane_generation(&cmds);
    assert!(picker(&model).is_none());
    answer_children(
        &mut model,
        OTHER,
        generation,
        Ok(gathered(other_rows(), false)),
    );
    assert_eq!(section_keys(&model), ["A-30"]);

    edit_answered(&mut model, MOVED, Err(server_error()));

    assert_eq!(section_keys(&model), [MOVED, "A-30"]);
    assert_eq!(progress_of(&model, EPIC), counted(1, 1, 3));
    assert_eq!(progress_of(&model, OTHER), counted(0, 1, 2));
    assert!(toast(&model).is_some());
}

#[test]
fn a_pick_into_a_cut_off_epic_leaves_the_count_of_its_row_as_it_was() {
    let mut model = cut_off_epics(&children_of(20));
    open_section(&mut model, children_of(20), true);

    pick(&mut model, LOOSE);

    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
    assert_eq!(section_keys(&model).len(), 21);
}

struct Asked {
    section: u64,
    progress: (u64, u64, Vec<String>),
}

fn refreshed(model: &mut AppModel) -> Asked {
    let cmds = send(model, Intent::Refresh);
    let listed = load_answered(
        model,
        "A",
        epics_load(&cmds).unwrap(),
        Ok(epics_answer(
            [EPIC, OTHER]
                .map(|key| crate::test_rows::row_with(key, key, "To Do"))
                .to_vec(),
            false,
        )),
    );
    Asked {
        section: pane_generation(&cmds),
        progress: query_of(&listed),
    }
}

fn leave_for_the_other_epic(model: &mut AppModel) {
    send(
        model,
        Intent::SelectEpic {
            key: OTHER.to_owned(),
        },
    );
}

#[test]
fn a_refused_pick_gives_the_count_of_its_epic_back() {
    for held in [1, 20] {
        for reads in ["none", "section", "progress", "both"] {
            for left in [false, true] {
                let case = format!("{held} {reads} {left}");
                let mut model = pane_open(children_of(held), false);
                let asked = refreshed(&mut model);
                pick(&mut model, LOOSE);
                let pending = counted(0, 0, held + 1);
                assert_eq!(progress_of(&model, EPIC), pending, "{case}");

                if ["section", "both"].contains(&reads) {
                    let answer = Ok(gathered(children_of(held), false));
                    answer_children(&mut model, EPIC, asked.section, answer);
                }
                if left {
                    leave_for_the_other_epic(&mut model);
                }
                if ["progress", "both"].contains(&reads) {
                    answer_progress(&mut model, &asked.progress, children_of(held));
                }
                assert_eq!(progress_of(&model, EPIC), pending, "{case}");

                edit_answered(&mut model, LOOSE, Err(server_error()));

                assert_eq!(progress_of(&model, EPIC), counted(0, 0, held), "{case}");
                if !left {
                    assert_eq!(section_keys(&model).len(), held, "{case}");
                    assert!(!section_keys(&model).contains(&LOOSE.to_owned()));
                    assert_eq!(section_progress(&model), Some(counted(0, 0, held)));
                }
            }
        }
    }
}

#[test]
fn two_refused_picks_in_either_order_give_the_count_of_the_epic_back() {
    for held in [1, 20] {
        for order in [[LOOSE, MOVED], [MOVED, LOOSE]] {
            let case = format!("{held} {order:?}");
            let mut model = pane_open(children_of(held), false);
            pick(&mut model, LOOSE);
            pick(&mut model, MOVED);

            edit_answered(&mut model, order[0], Err(server_error()));
            leave_for_the_other_epic(&mut model);
            edit_answered(&mut model, order[1], Err(server_error()));

            assert_eq!(progress_of(&model, EPIC), counted(0, 0, held), "{case}");
        }
    }
}

#[test]
fn a_confirmed_pick_into_a_cut_off_epic_reads_no_children_and_leaves_its_row_count() {
    let mut model = cut_off_epics(&children_of(20));
    open_section(&mut model, children_of(20), true);
    pick(&mut model, LOOSE);

    let cmds = confirm(&mut model, LOOSE, "new", Some(EPIC));

    assert!(!cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::ListPage {
            list: ListId::Children,
            ..
        }
    )));
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
    pick(&mut model, MOVED);
    edit_answered(&mut model, MOVED, Err(server_error()));
    assert_eq!(progress_of(&model, EPIC), cut_off_count(0, 0, 20));
}

#[test]
fn a_revoked_token_on_any_attach_call_ends_the_session_without_a_toast() {
    let revoked = || JiraError::status(401, Vec::new());
    for step in 0..3 {
        let mut model = opened();
        let cmds = open_picker(&mut model);
        if step == 0 {
            match types_of(&cmds) {
                Some(serial) => answer_types(&mut model, serial, Err(revoked())),
                None => answer(&mut model, &asked_of(&cmds).unwrap(), Err(revoked())),
            };
        } else {
            let ask = first_ask(&mut model, cmds);
            answer(&mut model, &ask, Ok((candidates(), None)));
            choose(&mut model, LOOSE);
            if step == 1 {
                edit_answered(&mut model, LOOSE, Err(revoked()));
            } else {
                edit_answered(&mut model, LOOSE, Ok(()));
                read_answered(&mut model, LOOSE, Err(revoked()));
            }
        }

        let snapshot = model.snapshot();
        assert!(matches!(snapshot.screen, Screen::SignIn(_)), "{step}");
        assert!(snapshot.message.is_none(), "{step}");
    }
}
