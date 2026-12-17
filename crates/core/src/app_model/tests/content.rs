use adf::{DescriptionView, from_markdown, to_view};
use jira_api::local_jira::descriptions;
use jira_api::{IssueContent, IssueDetail, IssueSummary, JiraError, SummaryFields};
use serde_json::{Map, Value, json};

use super::{
    answer, ask_the_list, copied, detail, groups, main, page, pane, select, select_issue, send,
    settled, turn_copy_on,
};
use crate::app_model::{AppModel, Cmd, Msg};
use crate::copy;
use crate::snapshot::{
    ContentControl, ContentView, EditorView, Intent, OpenedBy, PaneBody, Screen, Tab, TitleControl,
};
use crate::test_support::content_blocks;

const NOW: i64 = 1_000_000;
pub(super) const KEY: &str = "A-1";
pub(super) const DESCRIPTION: &str = "description";
const CRITERIA: &str = "customfield_4";
const ROLLOUT: &str = "customfield_6";
const ENVIRONMENT: &str = "environment";
const CFT: &str = "com.atlassian.jira.plugin.system.customfieldtypes:";

fn doc(markdown: &str) -> Value {
    from_markdown(markdown).unwrap()
}

fn panel() -> Value {
    json!({"type": "doc", "version": 1, "content": [
        {"type": "panel", "attrs": {"panelType": "info"}, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Held"}]}]}]})
}

fn editmeta() -> Value {
    let area = |name: &str, required: bool| {
        json!({"name": name, "required": required,
            "schema": {"type": "string", "custom": format!("{CFT}textarea")}})
    };
    json!({"fields": {
        "summary": {"name": "Summary", "schema": {"type": "string", "system": "summary"}},
        "description": {"name": "Description", "schema": {"type": "string", "system": "description"}},
        "environment": {"name": "Environment", "schema": {"type": "string", "system": "environment"}},
        "customfield_4": area("Acceptance criteria", false),
        "customfield_6": area("Rollout plan", true),
    }})
}

fn read_of(key: &str, values: &Value) -> IssueDetail {
    let mut read = detail(key, &format!("Summary of {key}"));
    let mut fields: Map<String, Value> = values.as_object().unwrap().clone();
    read.fields.description = fields.remove(DESCRIPTION).filter(|value| !value.is_null());
    read.fields.values = fields;
    read.editmeta = serde_json::from_value(editmeta()).unwrap();
    read
}

fn values() -> Value {
    json!({
        "description": doc("Old words"),
        "customfield_4": doc("- Old criterion"),
        "environment": null,
        "customfield_6": null,
    })
}

fn answer_read(model: &mut AppModel, generation: u64, result: Result<IssueDetail, JiraError>) {
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation,
        result,
    });
}

fn open_with(model: &mut AppModel, key: &str, values: &Value) {
    let generation = select_issue(model, key);
    answer_read(model, generation, Ok(read_of(key, values)));
}

fn ready_with(values: &Value) -> AppModel {
    let mut model = settled(&["A-1", "A-2"]);
    model.set_now(NOW);
    open_with(&mut model, KEY, values);
    model
}

pub(super) fn ready() -> AppModel {
    ready_with(&values())
}

fn blocks(model: &AppModel) -> Vec<ContentView> {
    content_blocks(pane(model))
}

fn find(model: &AppModel, field: &str) -> Option<ContentView> {
    blocks(model).into_iter().find(|block| block.field == field)
}

fn block(model: &AppModel, field: &str) -> ContentView {
    find(model, field).unwrap_or_else(|| panic!("no {field} block"))
}

fn editor(model: &AppModel, field: &str) -> EditorView {
    match block(model, field).control {
        ContentControl::Open(editor) => editor,
        other => panic!("expected the open {field} editor, got {other:?}"),
    }
}

fn open_editors(model: &AppModel) -> Vec<String> {
    blocks(model)
        .into_iter()
        .filter(|block| matches!(block.control, ContentControl::Open(_)))
        .map(|block| block.field)
        .collect()
}

fn start(model: &mut AppModel, field: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::StartContentEdit {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    )
}

fn submit(model: &mut AppModel, field: &str, text: &str) -> Vec<Cmd> {
    send(
        model,
        Intent::SubmitContent {
            key: KEY.to_owned(),
            field: field.to_owned(),
            text: text.to_owned(),
        },
    )
}

fn tab(model: &mut AppModel, field: &str, tab: Tab, text: &str) {
    send(
        model,
        Intent::ChooseContentTab {
            key: KEY.to_owned(),
            field: field.to_owned(),
            tab,
            text: text.to_owned(),
        },
    );
}

fn typed(model: &mut AppModel, field: &str) {
    send(
        model,
        Intent::SetContentText {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    );
}

fn cancel(model: &mut AppModel, field: &str) {
    send(
        model,
        Intent::CancelContentEdit {
            key: KEY.to_owned(),
            field: field.to_owned(),
        },
    );
}

pub(super) fn save(model: &mut AppModel, field: &str, text: &str) -> Vec<Cmd> {
    start(model, field);
    submit(model, field, text)
}

pub(super) fn sent(model: &mut AppModel, field: &str, result: Result<(), JiraError>) -> Vec<Cmd> {
    model.update(Msg::ContentSent {
        epoch: model.epoch,
        key: KEY.to_owned(),
        field: field.to_owned(),
        result,
    })
}

fn fields_of(field: &str, value: Value) -> IssueContent {
    let mut fields = Map::new();
    fields.insert(field.to_owned(), value);
    IssueContent {
        key: KEY.to_owned(),
        fields,
    }
}

pub(super) fn read_back(
    model: &mut AppModel,
    field: &str,
    result: Result<IssueContent, JiraError>,
) {
    model.update(Msg::ContentRead {
        epoch: model.epoch,
        key: KEY.to_owned(),
        field: field.to_owned(),
        result,
    });
}

fn confirm(model: &mut AppModel, field: &str, value: Value) {
    sent(model, field, Ok(()));
    read_back(model, field, Ok(fields_of(field, value)));
}

fn bad_request() -> JiraError {
    JiraError::Status {
        code: 400,
        messages: Vec::new(),
        fields: vec![jira_api::FieldError {
            id: DESCRIPTION.to_owned(),
            text: "Operation value must be an Atlassian Document".to_owned(),
        }],
    }
}

fn message(model: &AppModel) -> Option<String> {
    model.snapshot().message.map(|message| message.text)
}

fn row_age(model: &AppModel) -> String {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == KEY)
        .map(|row| {
            assert!(!row.saving, "a content save marks no row");
            row.age
        })
        .unwrap()
}

fn count_line(model: &AppModel) -> Option<String> {
    match pane(model).body {
        PaneBody::Shown { properties, .. } => properties.line.map(|line| line.text),
        other => panic!("expected the loaded pane, got {other:?}"),
    }
}

fn reveal(model: &mut AppModel) {
    send(model, Intent::ToggleEmptyFields);
}

fn shows(markdown: &str) -> DescriptionView {
    to_view(Some(&doc(markdown)))
}

fn body_of(cmds: &[Cmd]) -> Value {
    match cmds {
        [Cmd::SaveContent { edit, .. }] => edit.body(),
        other => panic!("expected one content save, got {} commands", other.len()),
    }
}

#[test]
fn a_description_offers_edit_or_add_by_its_content_and_nothing_off_the_screen() {
    let blank = json!({"type": "doc", "version": 1, "content": [{"type": "paragraph"}]});
    let empty = json!({"type": "doc", "version": 1, "content": []});
    let cases = [
        (doc("Words"), ContentControl::Edit),
        (blank, ContentControl::Edit),
        (Value::Null, ContentControl::Add),
        (empty, ContentControl::Add),
        (panel(), ContentControl::None),
    ];
    for (description, control) in cases {
        let mut values = values();
        values[DESCRIPTION] = description.clone();

        let model = ready_with(&values);

        let shown = block(&model, DESCRIPTION);
        assert_eq!(shown.control, control, "{description}");
        assert_eq!(shown.prefix, "description");
        assert_eq!(shown.empty_text, copy::NO_DESCRIPTION);
        assert_eq!(shown.lock_label, copy::OPEN_IN_BROWSER);
    }

    let mut model = settled(&["A-1"]);
    let generation = select_issue(&mut model, KEY);
    let mut off = read_of(KEY, &values());
    off.editmeta = jira_api::EditMeta::default();
    answer_read(&mut model, generation, Ok(off));

    let cmds = start(&mut model, DESCRIPTION);

    assert!(cmds.is_empty());
    assert_eq!(block(&model, DESCRIPTION).control, ContentControl::None);
}

#[test]
fn paragraph_blocks_follow_their_content_and_the_empty_fields_line() {
    let rule = json!({"type": "doc", "version": 1, "content": [{"type": "rule"}]});
    let underlined = json!({"type": "doc", "version": 1, "content": [{"type": "paragraph",
        "content": [{"type": "text", "text": " ", "marks": [{"type": "underline"}]}]}]});
    let mut values = values();
    values[CRITERIA] = panel();
    values[ENVIRONMENT] = rule;
    values[ROLLOUT] = underlined;
    let mut model = ready_with(&values);

    let criteria = block(&model, CRITERIA);
    assert_eq!(criteria.control, ContentControl::None);
    assert_eq!(
        criteria.lock_note.as_deref(),
        Some("Holds a panel. Edit in the browser.")
    );
    assert_eq!(criteria.lock_label, "Open Acceptance criteria in browser");
    assert_eq!(criteria.prefix, "paragraph-customfield_4");
    assert_eq!(find(&model, ENVIRONMENT), None);
    assert_eq!(find(&model, ROLLOUT), None);
    assert_eq!(count_line(&model).as_deref(), Some("2 empty fields"));

    reveal(&mut model);

    let environment = block(&model, ENVIRONMENT);
    assert_eq!(environment.control, ContentControl::Add);
    assert_eq!(environment.view, DescriptionView::Empty);
    assert_eq!(environment.empty_text, copy::EMPTY_PARAGRAPH);
    let mark_only = block(&model, ROLLOUT);
    assert_eq!(mark_only.control, ContentControl::None);
    assert!(mark_only.lock_note.is_some());
}

#[test]
fn the_editor_opens_on_the_markdown_and_only_one_stays_open() {
    let mut model = ready();
    send(
        &mut model,
        Intent::StartTitleEdit {
            key: KEY.to_owned(),
        },
    );

    let cmds = start(&mut model, DESCRIPTION);

    assert!(cmds.is_empty());
    let first = editor(&model, DESCRIPTION);
    assert_eq!(first.text, "Old words");
    assert_eq!(first.tab, Tab::Write);
    assert_eq!(first.message, None);
    assert_eq!(first.opened_by, OpenedBy::ByButton);
    assert_eq!(pane(&model).title_control, TitleControl::Editable);

    start(&mut model, CRITERIA);
    assert_eq!(open_editors(&model), [DESCRIPTION]);
    assert_eq!(editor(&model, DESCRIPTION), first);

    send(
        &mut model,
        Intent::StartTitleEdit {
            key: KEY.to_owned(),
        },
    );
    assert_eq!(open_editors(&model), [DESCRIPTION]);

    cancel(&mut model, CRITERIA);
    assert_eq!(open_editors(&model), [DESCRIPTION]);
    cancel(&mut model, DESCRIPTION);
    start(&mut model, CRITERIA);

    let second = editor(&model, CRITERIA);
    assert_eq!(second.text, "- Old criterion");
    assert!(second.revision > first.revision);
}

#[test]
fn preview_shows_what_save_would_send_and_write_drops_it() {
    let mut model = ready();
    start(&mut model, DESCRIPTION);

    tab(
        &mut model,
        DESCRIPTION,
        Tab::Preview,
        "# New\n\n@[x](accountId:y)",
    );

    let preview = editor(&model, DESCRIPTION);
    assert_eq!(preview.tab, Tab::Preview);
    assert_eq!(preview.text, "# New\n\n@[x](accountId:y)");
    assert_eq!(preview.preview, Some(shows("# New\n\n@[x](accountId:y)")));

    tab(&mut model, DESCRIPTION, Tab::Preview, " \n ");
    assert_eq!(editor(&model, DESCRIPTION).preview, None);

    tab(&mut model, DESCRIPTION, Tab::Write, "kept");
    let write = editor(&model, DESCRIPTION);
    assert_eq!((write.tab, write.text.as_str()), (Tab::Write, "kept"));
    assert_eq!(write.preview, None);
}

#[test]
fn an_empty_required_field_asks_for_text_on_either_tab_until_the_text_changes() {
    let mut model = ready();
    reveal(&mut model);
    start(&mut model, ROLLOUT);

    for chosen in [Tab::Write, Tab::Preview] {
        tab(&mut model, ROLLOUT, chosen, "");

        let cmds = submit(&mut model, ROLLOUT, "  ");

        assert!(cmds.is_empty());
        let open = editor(&model, ROLLOUT);
        assert_eq!(open.tab, chosen);
        assert_eq!(open.message.as_deref(), Some("Rollout plan is required."));
        assert_eq!(message(&model), None);
    }
    tab(&mut model, ROLLOUT, Tab::Write, "  ");
    assert!(editor(&model, ROLLOUT).message.is_some());

    typed(&mut model, ROLLOUT);

    assert_eq!(editor(&model, ROLLOUT).message, None);
}

#[test]
fn an_unchanged_save_closes_the_editor_and_sends_nothing() {
    let mut model = ready();

    for text in ["Old words", "\n Old words \n\n"] {
        let cmds = save(&mut model, DESCRIPTION, text);

        assert!(cmds.is_empty());
        assert_eq!(block(&model, DESCRIPTION).control, ContentControl::Edit);
        assert_eq!(message(&model), None);
    }
}

#[test]
fn a_changed_text_sends_the_one_field_and_shows_it_with_the_mark() {
    let mut model = ready();

    let cmds = save(&mut model, DESCRIPTION, "New words");

    assert_eq!(
        body_of(&cmds),
        json!({"fields": {"description": doc("New words")}})
    );
    let saving = block(&model, DESCRIPTION);
    assert_eq!(saving.view, shows("New words"));
    assert_eq!(saving.control, ContentControl::Saving { add: false });
    assert!(start(&mut model, DESCRIPTION).is_empty());
    assert!(submit(&mut model, DESCRIPTION, "Other").is_empty());
    assert_eq!(
        block(&model, DESCRIPTION).control,
        ContentControl::Saving { add: false }
    );

    start(&mut model, CRITERIA);
    assert_eq!(open_editors(&model), [CRITERIA]);
    assert_eq!(
        row_age(&model),
        row_age(&ready()),
        "the row keeps its time until the 204"
    );
}

#[test]
fn a_changed_text_keeps_the_ids_and_mentions_of_the_opened_content_also_when_sent_again() {
    let opened = descriptions::document("supported_only").unwrap();
    let changed = descriptions::document("one_paragraph_changed").unwrap();
    let expected = json!({"fields": {"description": changed}});
    let mut values = values();
    values[DESCRIPTION] = opened;
    let mut model = ready_with(&values);
    start(&mut model, DESCRIPTION);
    let text = editor(&model, DESCRIPTION).text.replace(
        "After the rule.",
        "After the rule, and one line the manager changed.",
    );

    let first = submit(&mut model, DESCRIPTION, &text);

    assert_eq!(body_of(&first), expected);
    sent(&mut model, DESCRIPTION, Err(bad_request()));
    let reopened = editor(&model, DESCRIPTION).text;

    let again = submit(&mut model, DESCRIPTION, &reopened);

    assert_eq!(body_of(&again), expected);
}

#[test]
fn a_blank_text_clears_a_field_with_content() {
    for (field, expected) in [
        (DESCRIPTION, json!({"fields": {"description": null}})),
        (CRITERIA, json!({"fields": {"customfield_4": null}})),
    ] {
        let mut model = ready();

        let cmds = save(&mut model, field, " \n\n ");

        assert_eq!(body_of(&cmds), expected);
        let saving = block(&model, field);
        assert_eq!(saving.view, DescriptionView::Empty);
        assert_eq!(saving.control, ContentControl::Saving { add: true });
    }
}

#[test]
fn a_cleared_paragraph_joins_the_empty_fields_line_when_its_save_ends() {
    let mut model = ready();
    assert_eq!(count_line(&model).as_deref(), Some("2 empty fields"));

    save(&mut model, CRITERIA, "");
    assert_eq!(count_line(&model).as_deref(), Some("2 empty fields"));
    assert!(find(&model, CRITERIA).is_some());

    confirm(&mut model, CRITERIA, Value::Null);

    assert_eq!(count_line(&model).as_deref(), Some("3 empty fields"));
    assert_eq!(find(&model, CRITERIA), None);
}

#[test]
fn a_first_fill_leaves_the_count_at_once_and_a_refusal_restores_it() {
    let mut model = ready();
    reveal(&mut model);
    start(&mut model, ENVIRONMENT);
    reveal(&mut model);
    assert_eq!(open_editors(&model), [ENVIRONMENT]);

    submit(&mut model, ENVIRONMENT, "Edge 120");

    assert_eq!(count_line(&model).as_deref(), Some("1 empty field"));
    assert_eq!(block(&model, ENVIRONMENT).view, shows("Edge 120"));

    sent(&mut model, ENVIRONMENT, Err(bad_request()));

    assert_eq!(count_line(&model).as_deref(), Some("2 empty fields"));
    assert_eq!(editor(&model, ENVIRONMENT).text, "Edge 120");
}

fn end_save(model: &mut AppModel, field: &str, confirmed: bool, kept: Value) {
    sent(model, field, Ok(()));
    let answer = if confirmed {
        Ok(fields_of(field, kept))
    } else {
        Err(JiraError::Unreachable)
    };
    read_back(model, field, answer);
}

fn one_empty_field_revealed() -> AppModel {
    let mut values = values();
    values[ROLLOUT] = doc("Rolled out");
    let mut model = ready_with(&values);
    reveal(&mut model);
    model
}

fn assert_criteria_collapsed_into_the_line(model: &AppModel, case: &str) {
    assert_eq!(
        count_line(model).as_deref(),
        Some("1 empty field"),
        "{case}"
    );
    assert_eq!(find(model, CRITERIA), None, "{case}");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cleared {
    AfterTheFillEnded,
    DuringTheFillEndingLast,
    DuringTheFillEndingFirst,
}

#[test]
fn a_line_a_save_brings_back_after_the_last_empty_field_was_filled_starts_collapsed() {
    let orders = [
        Cleared::AfterTheFillEnded,
        Cleared::DuringTheFillEndingLast,
        Cleared::DuringTheFillEndingFirst,
    ];
    for (confirmed, order) in [true, false]
        .into_iter()
        .flat_map(|confirmed| orders.map(|order| (confirmed, order)))
    {
        let case = format!("confirmed {confirmed}, {order:?}");
        let mut model = one_empty_field_revealed();
        save(&mut model, ENVIRONMENT, "Edge");
        assert_eq!(count_line(&model), None, "{case}");
        if order != Cleared::AfterTheFillEnded {
            save(&mut model, CRITERIA, "");
        }
        if order == Cleared::DuringTheFillEndingFirst {
            end_save(&mut model, CRITERIA, confirmed, Value::Null);
            assert_criteria_collapsed_into_the_line(&model, &case);
        }
        end_save(&mut model, ENVIRONMENT, confirmed, doc("Edge"));
        if order == Cleared::AfterTheFillEnded {
            save(&mut model, CRITERIA, "");
        }
        if order != Cleared::DuringTheFillEndingFirst {
            end_save(&mut model, CRITERIA, confirmed, Value::Null);
        }

        assert_criteria_collapsed_into_the_line(&model, &case);
    }
}

fn both_empty_fields_filled_and_the_first_ended(
    first: &str,
    second: &str,
    confirmed: bool,
) -> AppModel {
    let mut model = ready();
    reveal(&mut model);
    save(&mut model, first, "Edge");
    save(&mut model, second, "Wide");
    end_save(&mut model, first, confirmed, doc("Edge"));
    assert_eq!(count_line(&model), None);
    model
}

#[test]
fn a_refused_second_fill_brings_the_line_back_revealed() {
    for confirmed in [true, false] {
        for (first, second) in [(ENVIRONMENT, ROLLOUT), (ROLLOUT, ENVIRONMENT)] {
            let mut model = both_empty_fields_filled_and_the_first_ended(first, second, confirmed);

            sent(&mut model, second, Err(bad_request()));

            let line = count_line(&model);
            assert_eq!(line.as_deref(), Some(copy::HIDE_EMPTY_FIELDS), "{second}");
        }
    }
}

#[test]
fn a_clear_after_both_fills_ended_brings_the_line_back_collapsed() {
    for confirmed in [true, false] {
        let mut model =
            both_empty_fields_filled_and_the_first_ended(ENVIRONMENT, ROLLOUT, confirmed);
        end_save(&mut model, ROLLOUT, confirmed, doc("Wide"));
        save(&mut model, CRITERIA, "");

        end_save(&mut model, CRITERIA, confirmed, Value::Null);

        assert_criteria_collapsed_into_the_line(&model, &format!("confirmed {confirmed}"));
    }
}

#[test]
fn a_clear_that_ends_under_a_revealed_line_stays_revealed() {
    for confirmed in [true, false] {
        let mut model = ready();
        reveal(&mut model);
        save(&mut model, CRITERIA, "");

        end_save(&mut model, CRITERIA, confirmed, Value::Null);

        assert_eq!(count_line(&model).as_deref(), Some(copy::HIDE_EMPTY_FIELDS));
        assert_eq!(block(&model, CRITERIA).control, ContentControl::Add);
    }
}

#[test]
fn a_204_reads_the_field_back_and_jiras_content_wins_with_the_row_reading_now() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");

    let cmds = sent(&mut model, DESCRIPTION, Ok(()));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ReadContent { key, field, .. }] if key == KEY && field == DESCRIPTION
    ));
    assert_eq!(
        block(&model, DESCRIPTION).control,
        ContentControl::Saving { add: false }
    );
    model.set_now(NOW + 45);

    read_back(
        &mut model,
        DESCRIPTION,
        Ok(fields_of(DESCRIPTION, doc("Jira's words"))),
    );

    let ended = block(&model, DESCRIPTION);
    assert_eq!(ended.view, shows("Jira's words"));
    assert_eq!(ended.control, ContentControl::Edit);
    assert_eq!(ended.reread, None);
    assert_eq!(message(&model), None);
    assert_eq!(row_age(&model), "now");
    model.set_now(NOW + 60);
    assert_eq!(row_age(&model), "1m");
}

#[test]
fn a_list_read_asked_before_the_end_keeps_the_saves_time() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    let generation = ask_the_list(&mut model);
    confirm(&mut model, DESCRIPTION, doc("New words"));

    answer(&mut model, "A", generation, page(&["A-1", "A-2"]));

    assert_eq!(row_age(&model), "now");
}

#[test]
fn a_read_back_that_fails_keeps_the_sent_content_and_shows_the_re_read_line() {
    let failures = [
        JiraError::status(503, Vec::new()),
        JiraError::Unreachable,
        JiraError::Decode("missing field `fields`".to_owned()),
        JiraError::rate_limited(None),
    ];
    for failure in failures {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "New words");
        sent(&mut model, DESCRIPTION, Ok(()));

        read_back(&mut model, DESCRIPTION, Err(failure));

        let ended = block(&model, DESCRIPTION);
        assert_eq!(ended.view, shows("New words"));
        assert_eq!(ended.control, ContentControl::Edit);
        assert_eq!(ended.reread.as_deref(), Some(copy::REREAD));
        assert_eq!(message(&model), None);
        assert_eq!(row_age(&model), "now");

        start(&mut model, DESCRIPTION);
        typed(&mut model, DESCRIPTION);
        assert!(block(&model, DESCRIPTION).reread.is_some());
        submit(&mut model, DESCRIPTION, "New words");
        assert!(block(&model, DESCRIPTION).reread.is_some());
        save(&mut model, DESCRIPTION, "Newer words");
        assert_eq!(block(&model, DESCRIPTION).reread, None);
    }
}

#[test]
fn a_field_absent_from_the_read_back_is_confirmed_empty() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "");
    sent(&mut model, DESCRIPTION, Ok(()));

    read_back(
        &mut model,
        DESCRIPTION,
        Ok(IssueContent {
            key: KEY.to_owned(),
            fields: Map::new(),
        }),
    );

    let ended = block(&model, DESCRIPTION);
    assert_eq!(ended.view, DescriptionView::Empty);
    assert_eq!(ended.control, ContentControl::Add);
    assert_eq!(ended.reread, None);
}

#[test]
fn a_read_back_that_arrives_over_another_issue_changes_nothing_in_its_pane() {
    for (confirmed, loaded) in [(true, true), (false, true), (true, false), (false, false)] {
        let case = format!("confirmed {confirmed}, loaded {loaded}");
        let mut model = ready();
        reveal(&mut model);
        save(&mut model, DESCRIPTION, "New words");
        let generation = select_issue(&mut model, "A-2");
        if loaded {
            answer_read(&mut model, generation, Ok(read_of("A-2", &values())));
        }
        let before = pane(&model);

        end_save(&mut model, DESCRIPTION, confirmed, doc("Jira's words"));

        assert_eq!(pane(&model), before, "{case}");
        if !loaded {
            answer_read(&mut model, generation, Ok(read_of("A-2", &values())));
        }
        let shown = block(&model, DESCRIPTION);
        assert_eq!(shown.view, shows("Old words"), "{case}");
        assert_eq!(shown.reread, None, "{case}");
    }
}

#[test]
fn the_re_read_line_stays_through_cancel_and_clears_when_the_issue_is_opened_again() {
    let leaves: [fn(&mut AppModel); 2] = [
        |model| {
            send(model, Intent::ClosePane);
        },
        |model| open_with(model, "A-2", &values()),
    ];
    for leave in leaves {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "New words");
        end_save(&mut model, DESCRIPTION, false, Value::Null);
        start(&mut model, DESCRIPTION);

        cancel(&mut model, DESCRIPTION);

        assert_eq!(
            block(&model, DESCRIPTION).reread.as_deref(),
            Some(copy::REREAD)
        );

        leave(&mut model);
        open_with(&mut model, KEY, &values());

        assert_eq!(block(&model, DESCRIPTION).reread, None);
    }
}

#[test]
fn clearing_the_only_paragraph_brings_the_empty_fields_line_up_when_the_save_ends() {
    for confirmed in [true, false] {
        let mut model = settled(&["A-1"]);
        let generation = select_issue(&mut model, KEY);
        let mut read = read_of(KEY, &values());
        read.editmeta
            .fields
            .retain(|field| [DESCRIPTION, CRITERIA].contains(&field.id.as_str()));
        answer_read(&mut model, generation, Ok(read));
        assert_eq!(count_line(&model), None);

        save(&mut model, CRITERIA, "");

        assert_eq!(count_line(&model), None);
        assert!(find(&model, CRITERIA).is_some());

        end_save(&mut model, CRITERIA, confirmed, Value::Null);

        assert_criteria_collapsed_into_the_line(&model, &format!("confirmed {confirmed}"));
    }
}

#[test]
fn filling_the_only_empty_field_removes_the_line_at_once_and_a_refusal_brings_it_back() {
    for (collapsed_under_the_editor, restored) in
        [(false, copy::HIDE_EMPTY_FIELDS), (true, "1 empty field")]
    {
        let mut model = one_empty_field_revealed();
        start(&mut model, ENVIRONMENT);
        if collapsed_under_the_editor {
            reveal(&mut model);
        }

        submit(&mut model, ENVIRONMENT, "Edge");

        assert_eq!(count_line(&model), None);

        sent(&mut model, ENVIRONMENT, Err(bad_request()));

        assert_eq!(count_line(&model).as_deref(), Some(restored));
    }
}

#[test]
fn a_refusal_restores_the_content_toasts_and_reopens_the_editor_on_the_refused_text() {
    let mut model = ready();
    let age = row_age(&model);
    save(&mut model, DESCRIPTION, "  Refused words\n");
    let first = model.editor_revision;

    let cmds = sent(&mut model, DESCRIPTION, Err(bad_request()));

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::StartTimer { duration, .. }] if *duration == copy::SAVE_FAILURE_TIME
    ));
    assert_eq!(
        message(&model).as_deref(),
        Some("A-1 Description not saved: Operation value must be an Atlassian Document (HTTP 400)")
    );
    assert_eq!(row_age(&model), age);
    assert_eq!(block(&model, DESCRIPTION).view, shows("Old words"));
    let reopened = editor(&model, DESCRIPTION);
    assert_eq!(reopened.text, "  Refused words\n");
    assert_eq!(reopened.tab, Tab::Write);
    assert_eq!(reopened.opened_by, OpenedBy::Reopened);
    assert_eq!(
        reopened.message.as_deref(),
        Some("Operation value must be an Atlassian Document (HTTP 400)")
    );
    assert!(reopened.revision > first);

    let again = submit(&mut model, DESCRIPTION, "  Refused words\n");

    assert_eq!(
        body_of(&again),
        json!({"fields": {"description": doc("  Refused words\n")}})
    );
}

#[test]
fn a_refused_clear_reopens_empty_and_sends_the_clear_again() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "");

    sent(&mut model, DESCRIPTION, Err(bad_request()));

    assert_eq!(editor(&model, DESCRIPTION).text, "");
    let again = submit(&mut model, DESCRIPTION, "");
    assert_eq!(body_of(&again), json!({"fields": {"description": null}}));
}

#[test]
fn another_fields_error_alone_is_not_quoted_for_a_content_save() {
    let mut model = ready();
    save(&mut model, CRITERIA, "New");

    sent(&mut model, CRITERIA, Err(bad_request()));

    assert_eq!(
        message(&model).as_deref(),
        Some("A-1 Acceptance criteria not saved: Jira answered 400.")
    );
}

#[test]
fn a_refusal_opens_no_editor_over_another_editor_or_the_title_field() {
    for busy in [CRITERIA, "title"] {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "Refused");
        if busy == "title" {
            send(
                &mut model,
                Intent::StartTitleEdit {
                    key: KEY.to_owned(),
                },
            );
        } else {
            start(&mut model, CRITERIA);
        }
        let before = (open_editors(&model), pane(&model).title_control);

        sent(&mut model, DESCRIPTION, Err(bad_request()));

        assert_eq!((open_editors(&model), pane(&model).title_control), before);
        assert_eq!(block(&model, DESCRIPTION).view, shows("Old words"));
        assert_eq!(block(&model, DESCRIPTION).control, ContentControl::Edit);
        assert!(message(&model).is_some());
    }
}

#[test]
fn a_refusal_after_the_manager_left_toasts_the_saved_key_and_opens_nothing() {
    let moves: [fn(&mut AppModel); 4] = [
        |model| open_with(model, "A-2", &values()),
        |model| {
            send(model, Intent::ClosePane);
        },
        |model| {
            send(model, Intent::ClosePane);
            open_with(model, KEY, &values());
        },
        |model| {
            select(model, "B");
        },
    ];
    for leave in moves {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "Refused");
        leave(&mut model);

        sent(&mut model, DESCRIPTION, Err(bad_request()));

        assert!(message(&model).unwrap().starts_with("A-1 Description"));
        let shown = match model.snapshot().screen {
            Screen::Main(view) => view.pane,
            other => panic!("expected the main screen, got {other:?}"),
        };
        if shown.is_some() {
            assert_eq!(open_editors(&model), Vec::<String>::new());
            assert_eq!(block(&model, DESCRIPTION).view, shows("Old words"));
            assert_eq!(block(&model, DESCRIPTION).control, ContentControl::Edit);
        }
        assert!(main(&model).pane.is_none_or(|pane| pane.note.is_none()));
    }
}

#[test]
fn a_read_that_locked_the_field_during_a_refused_save_stays_shown() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "Refused");
    send(&mut model, Intent::ClosePane);
    let mut locked = values();
    locked[DESCRIPTION] = panel();
    open_with(&mut model, KEY, &locked);

    sent(&mut model, DESCRIPTION, Err(bad_request()));

    let shown = block(&model, DESCRIPTION);
    assert_eq!(shown.view, to_view(Some(&panel())));
    assert_eq!(shown.control, ContentControl::None);
}

#[test]
fn a_401_ends_the_session_without_a_toast() {
    for confirmed in [false, true] {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "New words");
        let unauthorised = JiraError::status(401, Vec::new());

        let cmds = if confirmed {
            sent(&mut model, DESCRIPTION, Ok(()));
            model.update(Msg::ContentRead {
                epoch: model.epoch,
                key: KEY.to_owned(),
                field: DESCRIPTION.to_owned(),
                result: Err(unauthorised),
            })
        } else {
            sent(&mut model, DESCRIPTION, Err(unauthorised))
        };

        assert!(
            !cmds
                .iter()
                .any(|cmd| matches!(cmd, Cmd::ReadContent { .. }))
        );
        assert!(!matches!(model.snapshot().screen, Screen::Main(_)));
        assert_eq!(message(&model), None);
    }
}

#[test]
fn a_reopened_pane_shows_the_pending_content_while_loading_and_over_a_late_read() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    send(&mut model, Intent::ClosePane);
    let generation = select_issue(&mut model, KEY);

    let held = block(&model, DESCRIPTION);
    assert_eq!(held.view, shows("New words"));
    assert_eq!(held.control, ContentControl::Saving { add: false });
    assert_eq!(pane(&model).held.len(), 1);

    answer_read(&mut model, generation, Ok(read_of(KEY, &values())));

    assert_eq!(block(&model, DESCRIPTION).view, shows("New words"));
    assert_eq!(
        block(&model, DESCRIPTION).control,
        ContentControl::Saving { add: false }
    );
    assert_eq!(pane(&model).held, []);
}

#[test]
fn a_save_that_ends_while_the_reopened_pane_loads_holds_its_content_over_that_read() {
    for confirmed in [true, false] {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "New words");
        send(&mut model, Intent::ClosePane);
        let generation = select_issue(&mut model, KEY);
        sent(&mut model, DESCRIPTION, Ok(()));
        let answer = if confirmed {
            Ok(fields_of(DESCRIPTION, doc("New words")))
        } else {
            Err(JiraError::Unreachable)
        };

        read_back(&mut model, DESCRIPTION, answer);

        let held = block(&model, DESCRIPTION);
        assert_eq!(held.view, shows("New words"));
        assert_eq!(held.control, ContentControl::None);
        assert_eq!(held.reread.is_some(), !confirmed);

        answer_read(&mut model, generation, Ok(read_of(KEY, &values())));

        let shown = block(&model, DESCRIPTION);
        assert_eq!(shown.view, shows("New words"));
        assert_eq!(shown.control, ContentControl::Edit);
        assert_eq!(shown.reread.is_some(), !confirmed);
    }
}

#[test]
fn a_held_block_keeps_the_fields_jira_name_after_its_save_ends() {
    let answers = [
        Ok(fields_of(CRITERIA, doc("New"))),
        Ok(fields_of(CRITERIA, panel())),
        Ok(fields_of(CRITERIA, Value::Null)),
        Err(JiraError::Unreachable),
    ];
    for answer in answers {
        let mut model = ready();
        save(&mut model, CRITERIA, "New");
        send(&mut model, Intent::ClosePane);
        let generation = select_issue(&mut model, KEY);
        sent(&mut model, CRITERIA, Ok(()));
        read_back(&mut model, CRITERIA, answer);

        for failed in [false, true] {
            if failed {
                answer_read(&mut model, generation, Err(JiraError::Unreachable));
            }
            let held = block(&model, CRITERIA);
            assert_eq!(held.name, "Acceptance criteria");
            assert_eq!(held.lock_label, "Open Acceptance criteria in browser");
            assert_eq!(held.control, ContentControl::None);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    ThenRead,
    ThenFailed,
    AfterFailed,
}

#[test]
fn a_refusal_under_a_reopened_pane_with_no_answer_holds_the_prior_content() {
    let fields = [
        (DESCRIPTION, "Description", shows("Old words")),
        (CRITERIA, "Acceptance criteria", shows("- Old criterion")),
        (ENVIRONMENT, "Environment", DescriptionView::Empty),
    ];
    let orders = [Refused::ThenRead, Refused::ThenFailed, Refused::AfterFailed];
    for ((field, name, prior), order) in fields
        .iter()
        .flat_map(|field| orders.map(|order| (field.clone(), order)))
    {
        let mut model = ready();
        reveal(&mut model);
        save(&mut model, field, "Refused");
        send(&mut model, Intent::ClosePane);
        let generation = select_issue(&mut model, KEY);
        let failure = || Err(JiraError::Unreachable);
        if order == Refused::AfterFailed {
            answer_read(&mut model, generation, failure());
        }

        sent(&mut model, field, Err(bad_request()));

        if order == Refused::ThenFailed {
            answer_read(&mut model, generation, failure());
        }
        let held = block(&model, field);
        assert_eq!(held.name, name, "{field} {order:?}");
        assert_eq!(held.view, prior, "{field} {order:?}");
        assert_eq!(held.control, ContentControl::None);
        assert_eq!(held.reread, None);
        assert_eq!(pane(&model).held.len(), 1);

        if order != Refused::ThenRead {
            send(&mut model, Intent::RetryIssue);
            assert_eq!(pane(&model).held, [], "{field} {order:?}");
        }
        let mut later = values();
        later[field] = doc("Jira's words");
        answer_read(&mut model, generation, Ok(read_of(KEY, &later)));

        let shown = block(&model, field);
        assert_eq!(shown.view, shows("Jira's words"), "{field} {order:?}");
        assert_eq!(shown.control, ContentControl::Edit);
        assert_eq!(open_editors(&model), Vec::<String>::new());
    }
}

#[test]
fn a_read_asked_again_after_the_end_shows_jiras_content() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    send(&mut model, Intent::ClosePane);
    let generation = select_issue(&mut model, KEY);
    confirm(&mut model, DESCRIPTION, doc("New words"));
    answer_read(&mut model, generation, Err(JiraError::Unreachable));
    assert_eq!(block(&model, DESCRIPTION).view, shows("New words"));

    send(&mut model, Intent::RetryIssue);
    assert_eq!(pane(&model).held, []);
    answer_read(&mut model, generation, Ok(read_of(KEY, &values())));

    assert_eq!(block(&model, DESCRIPTION).view, shows("Old words"));
}

#[test]
fn a_title_save_and_a_content_save_leave_each_others_value_and_mark() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    save_title(&mut model, "New title");
    confirm_title(&mut model, "New title");

    assert_eq!(pane(&model).title.as_deref(), Some("New title"));
    assert_eq!(
        block(&model, DESCRIPTION).control,
        ContentControl::Saving { add: false }
    );

    confirm(&mut model, DESCRIPTION, doc("New words"));

    assert_eq!(pane(&model).title.as_deref(), Some("New title"));
    assert_eq!(row_summary(&model), "New title");
}

fn save_title(model: &mut AppModel, title: &str) {
    send(
        model,
        Intent::StartTitleEdit {
            key: KEY.to_owned(),
        },
    );
    send(
        model,
        Intent::SubmitTitle {
            key: KEY.to_owned(),
            text: title.to_owned(),
        },
    );
}

fn title_sent(model: &mut AppModel) {
    model.update(Msg::TitleSent {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result: Ok(()),
    });
}

fn title_read_back(model: &mut AppModel, title: &str) {
    model.update(Msg::TitleRead {
        epoch: model.epoch,
        key: KEY.to_owned(),
        result: Ok(IssueSummary {
            key: KEY.to_owned(),
            fields: SummaryFields {
                summary: Some(title.to_owned()),
                updated: String::new(),
            },
        }),
    });
}

fn confirm_title(model: &mut AppModel, title: &str) {
    title_sent(model);
    title_read_back(model, title);
}

fn row_summary(model: &AppModel) -> String {
    groups(model)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.key == KEY)
        .unwrap()
        .summary
}

fn answer_the_list(model: &mut AppModel, generation: u64, title: &str) {
    let mut rows = page(&["A-1", "A-2"]);
    rows.rows[0].fields.summary = title.to_owned();
    answer(model, "A", generation, rows);
}

#[test]
fn a_list_read_asked_after_the_title_save_ended_replaces_its_title_past_a_content_end() {
    for content_confirmed in [true, false] {
        let mut model = ready();
        save(&mut model, DESCRIPTION, "New words");
        save_title(&mut model, "New title");
        confirm_title(&mut model, "New title");
        let generation = ask_the_list(&mut model);
        end_save(&mut model, DESCRIPTION, content_confirmed, doc("New words"));
        assert_eq!(row_summary(&model), "New title");

        answer_the_list(&mut model, generation, "Changed again in Jira");

        assert_eq!(row_summary(&model), "Changed again in Jira");
        assert_eq!(row_age(&model), "now");
    }
}

#[test]
fn a_list_read_asked_between_two_ends_keeps_only_the_later_saves_time() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    save_title(&mut model, "New title");
    sent(&mut model, DESCRIPTION, Ok(()));
    model.set_now(NOW + 120);
    confirm_title(&mut model, "New title");
    assert_eq!(row_age(&model), "now");
    let generation = ask_the_list(&mut model);
    read_back(
        &mut model,
        DESCRIPTION,
        Ok(fields_of(DESCRIPTION, doc("New words"))),
    );
    assert_eq!(row_age(&model), "now");
    model.set_now(NOW + 180);

    answer_the_list(&mut model, generation, "Changed again in Jira");

    assert_eq!(row_age(&model), "3m");
}

#[test]
fn signing_out_drops_the_editor_and_the_saves() {
    let mut model = ready();
    save(&mut model, DESCRIPTION, "New words");
    model.open_sign_in(None, crate::state::session::Mark::None);

    let cmds = sent(&mut model, DESCRIPTION, Err(bad_request()));

    assert!(cmds.is_empty());
    assert_eq!(message(&model), None);
}

#[test]
fn a_description_saved_while_the_issue_is_reopened_is_the_one_the_copy_writes() {
    let mut model = ready();
    turn_copy_on(&mut model);
    save(&mut model, DESCRIPTION, "New words");
    select_issue(&mut model, "A-2");
    let reopened = select_issue(&mut model, KEY);
    sent(&mut model, DESCRIPTION, Ok(()));
    let mut saved = fields_of(DESCRIPTION, doc("New words"));
    let after = "2026-11-19T09:00:11.000+0000";
    saved.fields.insert("updated".to_owned(), json!(after));
    read_back(&mut model, DESCRIPTION, Ok(saved));
    let mut late = values();
    late["updated"] = json!("2026-11-19T09:00:00.000+0000");

    let cmds = model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: reopened,
        result: Ok(read_of(KEY, &late)),
    });
    let files = copied(&mut model, cmds);

    let written: String = files.into_iter().map(|file| file.text).collect();
    assert!(written.contains("New words"), "{written}");
    assert!(!written.contains("Old words"), "{written}");
}

#[test]
fn a_description_jira_refused_while_the_issue_is_reopened_leaves_jiras_words_in_the_copy() {
    let mut model = ready();
    turn_copy_on(&mut model);
    save(&mut model, DESCRIPTION, "Refused words");
    select_issue(&mut model, "A-2");
    let reopened = select_issue(&mut model, KEY);
    sent(&mut model, DESCRIPTION, Err(bad_request()));
    let mut current = values();
    current["updated"] = json!("2026-11-19T09:00:11.000+0000");
    current["description"] = doc("Changed in Jira");

    let cmds = model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: reopened,
        result: Ok(read_of(KEY, &current)),
    });
    let written: String = copied(&mut model, cmds)
        .into_iter()
        .map(|file| file.text)
        .collect();

    assert!(written.contains("Changed in Jira"), "{written}");
}

#[test]
fn a_detail_with_no_usable_time_leaves_its_description_out_of_the_copy() {
    let mut model = ready();
    turn_copy_on(&mut model);
    let mut listed = values();
    listed["updated"] = json!("2026-11-19T09:00:11.000+0000");
    let pane = select_issue(&mut model, KEY);
    model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: pane + 1,
        result: Ok(read_of(KEY, &listed)),
    });
    let mut timeless = values();
    timeless["updated"] = json!("not a time");
    timeless["description"] = doc("Undated words");

    let cmds = model.update(Msg::IssueRead {
        epoch: model.epoch,
        generation: pane,
        result: Ok(read_of(KEY, &timeless)),
    });
    let files = copied(&mut model, cmds);

    let written: String = files.into_iter().map(|file| file.text).collect();
    assert!(written.contains("2026-11-19T09:00:11"), "{written}");
    assert!(!written.contains("Undated words"), "{written}");
}
