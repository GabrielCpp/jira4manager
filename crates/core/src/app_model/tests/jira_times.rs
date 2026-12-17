use jira_api::{
    IssueContent, IssueRow, IssueStatus, IssueSummary, ParentRef, StatusFields, SummaryFields,
};
use serde_json::{Map, json};

use super::create_child::{EPIC, epics_listed, pane_generation, selected};
use super::{
    attach, content as content_edit, copied, detail, epic_edit, kind, property_edit, remove, row,
    select_issue, send, settled, sign_in, title as title_edit, turn_copy_on,
};
use crate::app_model::{AppModel, Msg, NewRow};
use crate::snapshot::Intent;
use crate::snapshot::ListId;
use crate::state::groups::ListKind;
use crate::state::issue_list::{RowPatch, RowValue};
use crate::test_rows::status;
use jira_api::JiraError;

const BEFORE: &str = "2026-11-19T09:00:00.000+0000";
const GIVEN: &str = "2026-11-19T09:00:11.000+0000";
const LATER: &str = "2026-11-19T09:00:22.000+0000";
const ASKED: &str = "A-1";
const MOVED: &str = "B-9";

fn at(key: &str, updated: &str) -> IssueRow {
    let mut row = row(key, "To Do");
    updated.clone_into(&mut row.fields.updated);
    row
}

fn newer(key: &str) -> IssueRow {
    let mut row = at(key, GIVEN);
    "Newer".clone_into(&mut row.fields.summary);
    row.fields.status = status("Done");
    row
}

fn membership(key: &str) -> IssueRow {
    serde_json::from_value(json!({
        "key": key,
        "fields": {"parent": null, "status": status("Done"), "updated": GIVEN}
    }))
    .unwrap()
}

fn fields() -> Map<String, serde_json::Value> {
    Map::from_iter([("updated".to_owned(), json!(GIVEN))])
}

fn content(key: &str) -> IssueContent {
    IssueContent {
        key: key.to_owned(),
        fields: fields(),
    }
}

#[allow(clippy::too_many_lines)]
fn answers(epoch: u64, pane: u64, answered: &str) -> Vec<(&'static str, Msg)> {
    let asked = || ASKED.to_owned();
    let read = |key: &str| {
        let mut read = detail(key, "Newer");
        read.fields.status = status("Done");
        read.fields.values = fields();
        read
    };
    vec![
        (
            "a list page",
            Msg::ListPage {
                epoch,
                project: "A".to_owned(),
                list: ListId::Issues(ListKind::Open),
                generation: 0,
                asked: 0,
                token: None,
                result: Ok((vec![newer(ASKED)], None)),
            },
        ),
        (
            "a palette search",
            Msg::PaletteSearched {
                epoch,
                serial: 0,
                result: Ok(vec![newer(ASKED)]),
            },
        ),
        (
            "a new row",
            Msg::NewRowRead {
                epoch,
                project: "A".to_owned(),
                key: asked(),
                of: NewRow::Epic,
                result: Ok(newer(answered)),
            },
        ),
        (
            "a looked up issue",
            Msg::IssueLookedUp {
                epoch,
                key: asked(),
                serial: 0,
                result: Ok(newer(answered)),
            },
        ),
        (
            "a membership read",
            Msg::MembershipRead {
                epoch,
                key: asked(),
                result: Ok(membership(answered)),
            },
        ),
        (
            "the open pane's issue",
            Msg::IssueRead {
                epoch,
                generation: pane,
                result: Ok(read(answered)),
            },
        ),
        (
            "an issue with no pane left",
            Msg::IssueRead {
                epoch,
                generation: pane + 1,
                result: Ok(read(ASKED)),
            },
        ),
        (
            "a content read",
            Msg::ContentRead {
                epoch,
                key: asked(),
                field: "description".to_owned(),
                result: Ok(content(answered)),
            },
        ),
        (
            "a property read",
            Msg::PropertyRead {
                epoch,
                key: asked(),
                field: "priority".to_owned(),
                save: 0,
                result: Ok(content(answered)),
            },
        ),
        (
            "a removal read",
            Msg::RemovalRead {
                epoch,
                key: asked(),
                result: Ok(content(answered)),
            },
        ),
        (
            "a title read",
            Msg::TitleRead {
                epoch,
                key: asked(),
                result: Ok(IssueSummary {
                    key: answered.to_owned(),
                    fields: SummaryFields {
                        summary: Some("Newer".to_owned()),
                        updated: GIVEN.to_owned(),
                    },
                }),
            },
        ),
        (
            "a status read",
            Msg::StatusRead {
                epoch,
                key: asked(),
                result: Ok(IssueStatus {
                    key: answered.to_owned(),
                    fields: StatusFields {
                        status: status("Done"),
                        updated: GIVEN.to_owned(),
                    },
                }),
            },
        ),
    ]
}

fn sign_out_and_in(model: &mut AppModel) {
    model.update(Msg::Intent(Intent::SignOut));
    sign_in(model);
}

fn learned_under(
    key: &str,
    answered: &str,
    before_it_lands: fn(&mut AppModel),
) -> Vec<&'static str> {
    let mut learned = Vec::new();
    for at_index in 0.. {
        let mut model = settled(&[ASKED]);
        let pane = select_issue(&mut model, ASKED);
        let landing = answers(model.epoch, pane, answered);
        let Some((name, answer)) = landing.into_iter().nth(at_index) else {
            break;
        };

        before_it_lands(&mut model);
        model.update(answer);

        if jira_time(&model, &at(key, BEFORE)) == GIVEN {
            learned.push(name);
        }
    }
    learned
}

#[test]
fn every_answer_with_a_time_files_it_under_the_key_jira_names() {
    let all: Vec<_> = answers(0, 0, ASKED)
        .into_iter()
        .map(|(name, _)| name)
        .collect();

    assert_eq!(all.len(), 12);
    assert_eq!(learned_under(ASKED, ASKED, |_| {}), all);
}

#[test]
fn an_answer_under_a_new_key_files_nothing_under_the_key_asked_for() {
    let renamed = [
        "a new row",
        "a looked up issue",
        "a membership read",
        "the open pane's issue",
        "a content read",
        "a property read",
        "a removal read",
        "a title read",
        "a status read",
    ];
    let named_by_the_row = [
        "a list page",
        "a palette search",
        "an issue with no pane left",
    ];

    assert_eq!(learned_under(MOVED, MOVED, |_| {}), renamed);
    assert_eq!(learned_under(ASKED, MOVED, |_| {}), named_by_the_row);
}

#[test]
fn an_answer_from_an_earlier_sign_in_files_no_time() {
    assert_eq!(
        learned_under(ASKED, ASKED, sign_out_and_in),
        Vec::<&str>::new()
    );
}

#[test]
fn a_late_answer_for_the_issue_opened_before_files_nothing_under_the_open_one() {
    let mut model = settled(&[ASKED, MOVED]);
    let earlier = select_issue(&mut model, ASKED);
    select_issue(&mut model, MOVED);
    let mut late = detail(ASKED, "Summary");
    late.fields.values = fields();

    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: earlier,
        result: Ok(late),
    });

    assert_eq!(jira_time(&model, &at(ASKED, BEFORE)), GIVEN);
    assert_eq!(jira_time(&model, &at(MOVED, BEFORE)), BEFORE);
}

#[test]
fn signing_out_forgets_the_times_learned() {
    let mut model = settled(&[ASKED]);
    model.update(Msg::PaletteSearched {
        epoch: model.epoch,
        serial: 0,
        result: Ok(vec![newer(ASKED)]),
    });

    sign_out_and_in(&mut model);

    assert_eq!(jira_time(&model, &at(ASKED, BEFORE)), BEFORE);
}

fn older(key: &str) -> IssueRow {
    let mut row = at(key, BEFORE);
    "Older".clone_into(&mut row.fields.summary);
    row.fields.parent = Some(parent("A-7"));
    row
}

fn parent(key: &str) -> ParentRef {
    ParentRef {
        key: key.to_owned(),
        fields: None,
    }
}

fn words(model: &AppModel, row: &IssueRow) -> (String, String, Option<String>) {
    let filed = model.filed(row).unwrap_or_else(|| row.clone());
    (
        filed.fields.summary,
        filed.fields.status.name,
        filed.fields.parent.map(|parent| parent.key),
    )
}

#[test]
fn an_older_row_is_filed_with_every_word_a_later_answer_carried() {
    let mut filed = Vec::new();
    for at_index in 0..answers(0, 0, ASKED).len() {
        let mut model = settled(&[ASKED]);
        let pane = select_issue(&mut model, ASKED);
        let (name, answer) = answers(model.epoch, pane, ASKED).swap_remove(at_index);

        model.update(answer);

        let (title, status, parent) = words(&model, &older(ASKED));
        filed.push((name, title, status, parent.is_some()));
    }

    let kept = |name, title: &str, status: &str, parent| {
        (name, title.to_owned(), status.to_owned(), parent)
    };
    assert_eq!(
        filed,
        vec![
            kept("a list page", "Newer", "Done", false),
            kept("a palette search", "Newer", "Done", false),
            kept("a new row", "Newer", "Done", true),
            kept("a looked up issue", "Newer", "Done", false),
            kept("a membership read", "Older", "Done", false),
            kept("the open pane's issue", "Newer", "Done", false),
            kept("an issue with no pane left", "Newer", "Done", false),
            kept("a content read", "Older", "To Do", true),
            kept("a property read", "Older", "To Do", true),
            kept("a removal read", "Older", "To Do", false),
            kept("a title read", "Newer", "To Do", true),
            kept("a status read", "Older", "Done", true),
        ]
    );
}

fn rewrites_of_the_held_file(held: &str, answered: &str) -> Vec<(&'static str, Option<String>)> {
    (0..answers(0, 0, ASKED).len())
        .map(|at_index| {
            let mut model = settled(&[ASKED, MOVED]);
            searched(&mut model, older(held));
            turn_copy_on(&mut model);
            let pane = select_issue(&mut model, ASKED);
            let view = model.view_answer();
            let cmds = model.hand_over(view.shown, view.epics_view);
            copied(&mut model, cmds);
            let (name, answer) = answers(model.epoch, pane, answered).swap_remove(at_index);

            let cmds = model.update(answer);

            let files = copied(&mut model, cmds);
            let rewritten = files.into_iter().find(|file| file.path.contains(held));
            (name, rewritten.map(|file| file.text))
        })
        .collect()
}

#[test]
fn every_answer_rewrites_the_held_file_except_a_go_to_issue_one() {
    let go_to_issue = ["a palette search", "a looked up issue"];

    for (name, rewritten) in rewrites_of_the_held_file(ASKED, ASKED) {
        assert_eq!(
            rewritten.map(|text| text.contains(GIVEN)),
            (!go_to_issue.contains(&name)).then_some(true),
            "{name}"
        );
    }
}

#[test]
fn an_answer_under_a_new_key_leaves_the_file_of_the_key_asked_for() {
    let under_the_key_asked_for = ["a list page", "an issue with no pane left"];

    for (name, rewritten) in rewrites_of_the_held_file(ASKED, MOVED) {
        assert_eq!(
            rewritten.is_some(),
            under_the_key_asked_for.contains(&name),
            "{name}"
        );
    }
}

#[test]
fn an_answer_under_a_new_key_rewrites_the_held_file_of_that_key() {
    let another_key_or_go_to_issue = [
        "a list page",
        "a palette search",
        "a looked up issue",
        "an issue with no pane left",
    ];

    for (name, rewritten) in rewrites_of_the_held_file(MOVED, MOVED) {
        assert_eq!(
            rewritten.map(|text| text.contains(GIVEN)),
            (!another_key_or_go_to_issue.contains(&name)).then_some(true),
            "{name}"
        );
    }
}

fn jira_time(model: &AppModel, row: &IssueRow) -> String {
    model
        .filed(row)
        .map_or_else(|| row.fields.updated.clone(), |filed| filed.fields.updated)
}

#[test]
fn a_detail_older_than_the_row_leaves_its_description_out_of_the_copy() {
    let mut model = settled(&[ASKED]);
    turn_copy_on(&mut model);
    let pane = select_issue(&mut model, ASKED);
    let listed = answers(model.epoch, pane, ASKED).swap_remove(0).1;
    model.update(listed);
    let opened = |model: &mut AppModel, updated: &str, words: &str| {
        let mut read = detail(ASKED, "Newer");
        read.fields.description = Some(json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": words}]}
        ]}));
        read.fields.values = Map::from_iter([("updated".to_owned(), json!(updated))]);
        let cmds = model.update(Msg::IssueRead {
            epoch: model.epoch,
            generation: pane,
            result: Ok(read),
        });
        let files = copied(model, cmds);
        files.into_iter().map(|file| file.text).collect::<String>()
    };

    let late = opened(&mut model, BEFORE, "Old words");

    assert!(late.contains(GIVEN), "{late}");
    assert!(!late.contains("Old words"), "{late}");
    let current = opened(&mut model, GIVEN, "New words");
    assert!(current.contains("New words"), "{current}");
}

fn titled(title: &str, updated: &str) -> IssueRow {
    let mut row = at(ASKED, updated);
    title.clone_into(&mut row.fields.summary);
    row
}

fn search_asked_at(model: &mut AppModel, row: IssueRow, asked: u64) {
    let msg = Msg::PaletteSearched {
        epoch: model.epoch,
        serial: 0,
        result: Ok(vec![row]),
    };
    model.answered(msg, Some(asked));
}

#[test]
fn at_one_time_the_answer_asked_for_last_is_filed_whichever_lands_first() {
    for asked_in_landing_order in [[5, 6], [6, 5]] {
        let mut model = settled(&[ASKED]);
        for asked in asked_in_landing_order {
            search_asked_at(&mut model, titled(&format!("Asked {asked}"), GIVEN), asked);
        }

        assert_eq!(words(&model, &older(ASKED)).0, "Asked 6");
    }
}

#[test]
fn a_full_row_fills_the_words_a_partial_read_at_the_same_time_lacked() {
    let mut model = settled(&[ASKED]);
    searched(&mut model, titled("Old title", BEFORE));
    let epoch = model.epoch;
    model.update(Msg::ContentRead {
        epoch,
        key: ASKED.to_owned(),
        field: "description".to_owned(),
        result: Ok(content(ASKED)),
    });
    assert_eq!(words(&model, &older(ASKED)).0, "Old title");

    let asked_before_the_partial_read = model.clock - 1;
    search_asked_at(
        &mut model,
        titled("New title", GIVEN),
        asked_before_the_partial_read,
    );

    assert_eq!(words(&model, &older(ASKED)).0, "New title");
}

fn title_answer(epoch: u64, title: &str, updated: &str) -> Msg {
    Msg::TitleRead {
        epoch,
        key: ASKED.to_owned(),
        result: Ok(IssueSummary {
            key: ASKED.to_owned(),
            fields: SummaryFields {
                summary: Some(title.to_owned()),
                updated: updated.to_owned(),
            },
        }),
    }
}

#[test]
fn a_read_back_that_lands_after_a_later_edit_leaves_that_edit_filed() {
    let mut model = super::title::saving();
    let epoch = model.epoch;
    super::title::sent(&mut model, ASKED, Ok(()));
    assert!(model.title_saves.get(ASKED).is_some());
    searched(&mut model, titled("Theirs", LATER));

    model.update(title_answer(epoch, "Mine", GIVEN));

    assert!(model.title_saves.get(ASKED).is_none());
    assert_eq!(words(&model, &older(ASKED)).0, "Theirs");
    assert_eq!(jira_time(&model, &older(ASKED)), LATER);
}

fn retyped(key: &str) -> IssueRow {
    let mut row = newer(key);
    row.fields.issuetype = Some(kind("10003", "Story"));
    row.fields.parent = Some(parent("A-8"));
    row
}

fn type_of(model: &AppModel, row: &IssueRow) -> Option<String> {
    let filed = model.filed(row).unwrap_or_else(|| row.clone());
    filed.fields.issuetype.map(|kind| kind.name)
}

fn searched(model: &mut AppModel, row: IssueRow) {
    model.update(Msg::PaletteSearched {
        epoch: model.epoch,
        serial: 0,
        result: Ok(vec![row]),
    });
}

#[test]
fn an_older_row_is_filed_with_the_newest_type_a_row_carried() {
    let mut model = settled(&[ASKED]);
    searched(&mut model, newer(ASKED));
    assert_eq!(type_of(&model, &older(ASKED)).as_deref(), Some("Task"));
    let mut latest = retyped(ASKED);
    LATER.clone_into(&mut latest.fields.updated);

    searched(&mut model, latest);

    assert_eq!(type_of(&model, &older(ASKED)).as_deref(), Some("Story"));
}

type LaterRead<'a> = (&'a dyn Fn(u64) -> Msg, &'a str, &'a str);

#[test]
fn a_later_read_of_one_field_keeps_the_other_words_heard_before_it() {
    let status_read = |epoch| Msg::StatusRead {
        epoch,
        key: ASKED.to_owned(),
        result: Ok(IssueStatus {
            key: ASKED.to_owned(),
            fields: StatusFields {
                status: status("Blocked"),
                updated: LATER.to_owned(),
            },
        }),
    };
    let content_read = |epoch| {
        let mut read = content(ASKED);
        read.fields.insert("updated".to_owned(), json!(LATER));
        Msg::ContentRead {
            epoch,
            key: ASKED.to_owned(),
            field: "description".to_owned(),
            result: Ok(read),
        }
    };
    let title_read = |epoch| Msg::TitleRead {
        epoch,
        key: ASKED.to_owned(),
        result: Ok(IssueSummary {
            key: ASKED.to_owned(),
            fields: SummaryFields {
                summary: Some("Retitled".to_owned()),
                updated: LATER.to_owned(),
            },
        }),
    };
    let cases: [LaterRead; 3] = [
        (&status_read, "Newer", "Blocked"),
        (&content_read, "Newer", "Done"),
        (&title_read, "Retitled", "Done"),
    ];
    for (later_read, title, status_name) in cases {
        let mut model = settled(&[ASKED]);
        searched(&mut model, retyped(ASKED));

        model.update(later_read(model.epoch));

        assert_eq!(
            words(&model, &older(ASKED)),
            (
                title.to_owned(),
                status_name.to_owned(),
                Some("A-8".to_owned())
            )
        );
        assert_eq!(type_of(&model, &older(ASKED)).as_deref(), Some("Story"));
        assert_eq!(jira_time(&model, &older(ASKED)), LATER);
    }
}

#[test]
fn an_older_answer_that_lands_late_keeps_the_newer_words() {
    let latest = (
        "Latest".to_owned(),
        "Blocked".to_owned(),
        Some("A-8".to_owned()),
    );
    let mut overwritten = Vec::new();
    for at_index in 0..answers(0, 0, ASKED).len() {
        let mut model = settled(&[ASKED]);
        let pane = select_issue(&mut model, ASKED);
        for key in [ASKED, MOVED] {
            let mut row = retyped(key);
            "Latest".clone_into(&mut row.fields.summary);
            row.fields.status = status("Blocked");
            LATER.clone_into(&mut row.fields.updated);
            searched(&mut model, row);
        }
        let (name, answer) = answers(model.epoch, pane, ASKED).swap_remove(at_index);

        model.update(answer);

        if [ASKED, MOVED].iter().any(|key| {
            words(&model, &older(key)) != latest || jira_time(&model, &older(key)) != LATER
        }) {
            overwritten.push(name);
        }
    }

    assert_eq!(overwritten, Vec::<&str>::new());
}

#[test]
fn a_children_page_of_the_epic_left_behind_files_nothing_under_the_open_one() {
    let mut model = epics_listed().0;
    let left = selected(&mut model);
    let asked = model.generation;
    let open = pane_generation(&send(
        &mut model,
        Intent::SelectEpic {
            key: "A-2".to_owned(),
        },
    ));
    let page = |model: &mut AppModel, generation, key: &str| {
        model.update(Msg::ListPage {
            epoch: model.epoch,
            project: "A".to_owned(),
            list: ListId::Children,
            generation,
            asked,
            token: None,
            result: Ok((vec![at(key, GIVEN)], None)),
        });
    };

    page(&mut model, left, "A-41");
    page(&mut model, open, "A-42");

    assert_eq!(words(&model, &older("A-41")).2.as_deref(), Some("A-7"));
    assert_eq!(words(&model, &older("A-42")).2.as_deref(), Some("A-2"));
}

#[test]
fn an_older_children_page_leaves_a_moved_child_out_of_the_open_epic() {
    let mut model = epics_listed().0;
    turn_copy_on(&mut model);
    let mut moved = at("A-41", LATER);
    moved.fields.parent = None;
    let cmds = model.update(Msg::PaletteSearched {
        epoch: model.epoch,
        serial: 0,
        result: Ok(vec![moved]),
    });
    copied(&mut model, cmds);
    let generation = selected(&mut model);

    let cmds = model.update(Msg::ListPage {
        epoch: model.epoch,
        project: "A".to_owned(),
        list: ListId::Children,
        generation,
        asked: model.generation,
        token: None,
        result: Ok((vec![at("A-41", BEFORE), at("A-42", BEFORE)], None)),
    });
    let paths: Vec<String> = copied(&mut model, cmds)
        .into_iter()
        .map(|file| file.path)
        .collect();

    let under_the_epic = |key: &str| {
        paths
            .iter()
            .any(|path| path.contains(&format!("{EPIC}/")) && path.contains(key))
    };
    assert!(under_the_epic("A-42"), "{paths:?}");
    assert!(!under_the_epic("A-41"), "{paths:?}");
}

struct SaveFlow {
    name: &'static str,
    key: &'static str,
    ready: fn() -> AppModel,
    save: fn(&mut AppModel),
    fail_read_back: fn(&mut AppModel),
}

fn unread() -> JiraError {
    JiraError::Unreachable
}

fn save_flows() -> Vec<SaveFlow> {
    vec![
        SaveFlow {
            name: "a title",
            key: content_edit::KEY,
            ready: title_edit::ready,
            save: |model| {
                title_edit::save(model, content_edit::KEY, title_edit::NEW);
                title_edit::sent(model, content_edit::KEY, Ok(()));
            },
            fail_read_back: |model| {
                model.update(Msg::TitleRead {
                    epoch: model.epoch,
                    key: content_edit::KEY.to_owned(),
                    result: Err(unread()),
                });
            },
        },
        SaveFlow {
            name: "a description",
            key: content_edit::KEY,
            ready: content_edit::ready,
            save: |model| {
                content_edit::save(model, content_edit::DESCRIPTION, "Mine");
                content_edit::sent(model, content_edit::DESCRIPTION, Ok(()));
            },
            fail_read_back: |model| {
                content_edit::read_back(model, content_edit::DESCRIPTION, Err(unread()));
            },
        },
        SaveFlow {
            name: "a status",
            key: epic_edit::OPENED,
            ready: || epic_edit::opened().0,
            save: |model| {
                epic_edit::pick_done(model);
                epic_edit::transition_ran(model);
            },
            fail_read_back: |model| {
                model.update(Msg::StatusRead {
                    epoch: model.epoch,
                    key: epic_edit::OPENED.to_owned(),
                    result: Err(unread()),
                });
            },
        },
        SaveFlow {
            name: "a parent property",
            key: content_edit::KEY,
            ready: property_edit::ready,
            save: |model| {
                property_edit::pick(model, "parent", "none");
                model.update(Msg::PropertySent {
                    epoch: model.epoch,
                    key: content_edit::KEY.to_owned(),
                    field: "parent".to_owned(),
                    result: Ok(()),
                });
            },
            fail_read_back: |model| {
                let save = model.property_saves.iter().map(|(_, save)| save.id).next();
                model.update(Msg::PropertyRead {
                    epoch: model.epoch,
                    key: content_edit::KEY.to_owned(),
                    field: "parent".to_owned(),
                    save: save.unwrap(),
                    result: Err(unread()),
                });
            },
        },
        SaveFlow {
            name: "an attached child",
            key: attach::LOOSE,
            ready: attach::opened,
            save: |model| {
                attach::pick(model, attach::LOOSE);
                attach::edit_answered(model, attach::LOOSE, Ok(()));
            },
            fail_read_back: |model| {
                attach::read_answered(model, attach::LOOSE, Err(unread()));
            },
        },
        SaveFlow {
            name: "a removed child",
            key: remove::TO_DO,
            ready: remove::opened,
            save: |model| {
                remove::remove(model, remove::TO_DO);
                remove::cleared(model, remove::TO_DO, Ok(()));
            },
            fail_read_back: |model| {
                remove::read(model, remove::TO_DO, Err(unread()));
            },
        },
    ]
}

fn jiras_words(model: &AppModel, key: &str) -> (String, String, Option<String>, Option<String>) {
    let (title, status, parent) = words(model, &older(key));
    let description = model
        .filed_description(key)
        .and_then(|doc| doc["content"][0]["content"][0]["text"].as_str())
        .map(str::to_owned);
    (title, status, parent, description)
}

#[test]
fn a_save_whose_read_back_failed_files_jiras_last_words() {
    for flow in save_flows() {
        let mut model = (flow.ready)();
        let mut read = detail(flow.key, "Base");
        read.fields.values = Map::from_iter([("updated".to_owned(), json!(BEFORE))]);
        read.fields.description = Some(json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Base"}]}
        ]}));
        model.update(Msg::IssueRead {
            epoch: model.epoch,
            generation: 0,
            result: Ok(read),
        });
        let mut listed = at(flow.key, BEFORE);
        "Base".clone_into(&mut listed.fields.summary);
        listed.fields.parent = Some(parent("A-7"));
        searched(&mut model, listed);
        let jiras = jiras_words(&model, flow.key);
        assert_eq!(jiras.3.as_deref(), Some("Base"), "{}", flow.name);

        (flow.save)(&mut model);
        (flow.fail_read_back)(&mut model);

        assert_eq!(jiras_words(&model, flow.key), jiras, "{}", flow.name);
    }
}

fn filed_title_of(answers: [(&str, &str, u64); 2]) -> String {
    let mut model = settled(&[ASKED]);
    for (title, updated, asked) in answers {
        search_asked_at(&mut model, titled(title, updated), asked);
    }
    words(&model, &older(ASKED)).0
}

#[test]
fn answers_are_ordered_by_the_instant_to_the_millisecond_across_offsets() {
    for (earlier, later) in [
        (
            "2026-11-19T09:00:11.200+0000",
            "2026-11-19T09:00:11.700+0000",
        ),
        (
            "2026-11-19T10:00:11.000+0100",
            "2026-11-19T09:00:22.000+0000",
        ),
        (
            "2026-11-19T09:00:11.000+0000",
            "2026-11-19T04:00:22.000-0500",
        ),
    ] {
        for (asked_earlier, asked_later) in [(5, 6), (6, 5)] {
            let old = ("Earlier", earlier, asked_earlier);
            let new = ("Later", later, asked_later);
            for landed in [[old, new], [new, old]] {
                assert_eq!(filed_title_of(landed), "Later", "{landed:?}");
            }
        }
    }
    let east = ("Asked first", "2026-11-19T10:00:11.200+0100", 5);
    let utc = ("Asked last", "2026-11-19T09:00:11.200+0000", 6);
    for landed in [[east, utc], [utc, east]] {
        assert_eq!(filed_title_of(landed), "Asked last", "{landed:?}");
    }
}

#[test]
fn a_save_changes_no_word_of_the_file_before_jira_answers() {
    let mut model = settled(&[ASKED]);
    searched(&mut model, newer(ASKED));
    let jiras = words(&model, &older(ASKED));

    model.keep(
        ASKED,
        RowPatch {
            summary: Some("Edited".to_owned()),
            status: Some(status("In Progress")),
            values: vec![RowValue::Parent(Some(parent("A-8")))],
            updated: Some(LATER.to_owned()),
        },
    );

    assert_eq!(words(&model, &older(ASKED)), jiras);
    assert_eq!(jira_time(&model, &older(ASKED)), GIVEN);
}

#[test]
fn a_read_back_of_the_parent_with_no_parent_takes_the_issue_out_of_its_epic() {
    let read_back_of = |field: &str| {
        let mut model = settled(&[ASKED]);
        searched(&mut model, older(ASKED));
        let epoch = model.epoch;
        model.update(Msg::PropertyRead {
            epoch,
            key: ASKED.to_owned(),
            field: field.to_owned(),
            save: 0,
            result: Ok(content(ASKED)),
        });
        words(&model, &older(ASKED)).2
    };

    assert_eq!(read_back_of("parent"), None);
    assert_eq!(
        read_back_of("priority"),
        older(ASKED).fields.parent.map(|parent| parent.key)
    );
}
