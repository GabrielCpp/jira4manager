#![allow(clippy::unwrap_used)]

mod support;

use j4m_core::Intent;
use j4m_core::snapshot::ListKind;
use j4m_core::test_support::CoreHarness;
use jira_api::JiraError;
use jira_api::local_jira::{Call, FakeJira};
use support::large::{answered, assert_filtering, refused, summaries, view_count};
use support::search::{self, done_jqls, open_jqls};
use support::{
    after_pause, group_views, issues_view, row_keys, shown_group, tick_type, toolbar_view,
    type_text,
};

const ORDER: &str = " ORDER BY priority DESC, updated DESC";
const BUG: &str = "Export timeout on the claims report";

fn site() -> (FakeJira, CoreHarness) {
    search::site(&[])
}

fn scope_of(fake: &FakeJira) -> String {
    let first = open_jqls(fake).remove(0);
    first.strip_suffix(ORDER).unwrap().to_owned()
}

fn with_text(fake: &FakeJira, clause: &str) -> String {
    format!("{} AND {clause}{ORDER}", scope_of(fake))
}

fn all_summaries(harness: &CoreHarness) -> Vec<String> {
    group_views(harness).iter().flat_map(summaries).collect()
}

#[test]
fn a_text_goes_to_jira_once_after_the_pause_and_the_list_shows_what_it_answers() {
    let (fake, harness) = site();
    let before = open_jqls(&fake).len();
    let held = fake.hold(Call::SearchOpen);

    type_text(&harness, "export");
    type_text(&harness, "export time");
    harness.settle();
    assert_eq!(open_jqls(&fake).len(), before);

    after_pause(&harness);
    harness.settle();

    let sent = open_jqls(&fake);
    assert_eq!(sent.len(), before + 1);
    assert_eq!(
        sent[before],
        with_text(&fake, "text ~ \"export\" AND text ~ \"time*\"")
    );
    assert_filtering(&harness);

    held.release();
    answered(&harness);

    assert!(!issues_view(&harness).dimmed);
    assert_eq!(view_count(&harness).as_deref(), Some("2 issues"));
    assert!(all_summaries(&harness).contains(&BUG.to_owned()));
    assert_eq!(toolbar_view(&harness).filters.text.text, "export time");
}

#[test]
fn typing_on_makes_the_earlier_answer_stale() {
    let (fake, harness) = site();
    let first = fake.hold_where(Call::SearchOpen, &with_text(&fake, "text ~ \"export*\""));

    type_text(&harness, "export");
    after_pause(&harness);
    harness.settle();
    let second = fake.hold_where(
        Call::SearchOpen,
        &with_text(&fake, "text ~ \"export\" AND text ~ \"time*\""),
    );
    type_text(&harness, "export time");
    after_pause(&harness);
    harness.settle();

    second.release();
    harness.settle();
    first.release();
    answered(&harness);

    assert_eq!(view_count(&harness).as_deref(), Some("2 issues"));
    assert_eq!(all_summaries(&harness).len(), 2);
    assert_eq!(toolbar_view(&harness).filters.text.text, "export time");
}

#[test]
fn the_stale_answer_arriving_last_is_not_drawn() {
    let (fake, harness) = site();
    let first = fake.hold_where(Call::SearchOpen, &with_text(&fake, "text ~ \"export*\""));

    type_text(&harness, "export");
    after_pause(&harness);
    harness.settle();
    type_text(&harness, "export time");
    after_pause(&harness);
    answered(&harness);
    let drawn = row_keys(&harness);
    assert_eq!(drawn.len(), 2);

    first.release();
    harness.settle();

    assert_eq!(row_keys(&harness), drawn);
    assert!(!issues_view(&harness).dimmed);
}

#[test]
fn emptying_the_text_sends_what_is_left() {
    let (fake, harness) = site();
    tick_type(&harness, "Bug");
    type_text(&harness, "export");
    after_pause(&harness);
    answered(&harness);
    let with_both = open_jqls(&fake).pop().unwrap();
    assert!(with_both.contains("text ~ \"export*\""), "{with_both}");
    assert!(with_both.contains("issuetype in ("), "{with_both}");

    type_text(&harness, "");
    after_pause(&harness);
    answered(&harness);

    let sent = open_jqls(&fake).pop().unwrap();
    assert!(!sent.contains("text ~"), "{sent}");
    assert!(sent.contains("issuetype in ("), "{sent}");
    assert_eq!(toolbar_view(&harness).filters.text.text, "");
}

#[test]
fn the_text_the_view_already_holds_sends_nothing_and_a_typed_then_deleted_letter_sends_one() {
    let (fake, harness) = site();
    type_text(&harness, "export");
    after_pause(&harness);
    answered(&harness);
    let sent = open_jqls(&fake).len();

    type_text(&harness, "export");
    after_pause(&harness);
    harness.settle();
    assert_eq!(open_jqls(&fake).len(), sent);

    type_text(&harness, "exporta");
    type_text(&harness, "export");
    after_pause(&harness);
    answered(&harness);
    assert_eq!(open_jqls(&fake).len(), sent + 1);
}

#[test]
fn a_key_comes_first_in_its_group() {
    let (fake, harness) = site();
    type_text(&harness, "export");
    after_pause(&harness);
    answered(&harness);
    let key = group_views(&harness)
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.summary == BUG)
        .unwrap()
        .key;

    type_text(&harness, &key.to_lowercase());
    after_pause(&harness);
    answered(&harness);

    let sent = open_jqls(&fake).pop().unwrap();
    assert!(sent.contains(&format!("(key = {key} OR text ~ ")), "{sent}");
    let group = group_views(&harness)
        .into_iter()
        .find(|group| group.rows.iter().any(|row| row.key == key))
        .unwrap();
    assert_eq!(group.rows[0].key, key);
}

#[test]
fn a_key_that_names_no_issue_falls_back_to_the_text_search() {
    let (fake, harness) = site();
    let open = open_jqls(&fake).len();

    type_text(&harness, "case-99999999");
    after_pause(&harness);
    answered(&harness);

    let sent = open_jqls(&fake);
    assert_eq!(sent.len(), open + 2, "{sent:?}");
    assert!(sent[open].contains("(key = CASE-99999999 OR "), "{sent:?}");
    let plain = &sent[open + 1];
    assert!(!plain.contains("key = "), "{plain}");
    assert!(plain.contains("text ~ \"case\\\\-99999999*\""), "{plain}");
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_list_that_fell_back_without_the_key_never_asks_the_key_again_for_its_later_pages() {
    let (fake, harness) = site();
    let open = open_jqls(&fake).len();

    type_text(&harness, "large-1");
    after_pause(&harness);
    answered(&harness);
    harness.settle();

    let sent = open_jqls(&fake).split_off(open);
    let keyed = sent.iter().filter(|jql| jql.contains("key = ")).count();
    assert_eq!(keyed, 1, "{sent:?}");
    assert!(
        sent.len() >= 4,
        "the list pages past its first page: {sent:?}"
    );
    assert!(sent[0].contains("key = LARGE-1"), "{sent:?}");
    assert!(
        sent[1..].iter().all(|jql| !jql.contains("key = ")),
        "{sent:?}"
    );
    let before = open_jqls(&fake).len();

    type_text(&harness, "large-12");
    after_pause(&harness);
    answered(&harness);
    harness.settle();

    let sent = open_jqls(&fake).split_off(before);
    assert!(sent[0].contains("key = LARGE-12"), "{sent:?}");
    assert_eq!(
        sent.iter().filter(|jql| jql.contains("key = ")).count(),
        1,
        "{sent:?}"
    );
}

#[test]
fn a_400_on_a_key_shaped_text_is_shown_from_the_search_without_the_key() {
    let (fake, harness) = site();
    let key = row_keys(&harness).remove(0);
    let open = open_jqls(&fake).len();
    fake.refuse_next(Call::SearchOpen, 400);
    fake.refuse_next(Call::SearchOpen, 400);

    type_text(&harness, &key);
    after_pause(&harness);
    harness.settle();

    let sent = open_jqls(&fake).split_off(open);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].contains(&format!("key = {key}")), "{sent:?}");
    assert!(!sent[1].contains("key = "), "{sent:?}");
    assert!(refused(&harness).is_some());
}

#[test]
fn a_refused_key_falls_back_whatever_language_jira_words_the_refusal_in() {
    let (fake, harness) = site();
    let open = open_jqls(&fake).len();
    fake.fail_next(
        Call::SearchOpen,
        JiraError::status(
            400,
            vec!["Aucune demande n'a la clé 'CASE-99999999'.".to_owned()],
        ),
    );

    type_text(&harness, "case-99999999");
    after_pause(&harness);
    answered(&harness);

    let sent = open_jqls(&fake).split_off(open);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(!sent[1].contains("key = "), "{sent:?}");
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_lone_quote_and_blank_spaces_are_no_text() {
    let (fake, harness) = site();
    let everything = row_keys(&harness);

    for text in ["\"", "   "] {
        type_text(&harness, text);
        after_pause(&harness);
        answered(&harness);
        let sent = open_jqls(&fake).pop().unwrap();
        assert!(!sent.contains("text ~"), "{text:?} {sent}");
        assert_eq!(refused(&harness), None);
        assert_eq!(row_keys(&harness), everything);
    }

    type_text(&harness, "export \"timeout");
    after_pause(&harness);
    answered(&harness);
    assert!(all_summaries(&harness).contains(&BUG.to_owned()));
    assert_eq!(refused(&harness), None);
}

#[test]
fn a_key_in_lower_case_goes_in_upper_case_to_both_lists_and_a_finished_issue_shows_in_the_done_list()
 {
    let (fake, harness) = site();
    harness.send(Intent::ToggleShowDone);
    harness.settle();
    let done_key = shown_group(&harness, ListKind::Done)
        .unwrap()
        .rows
        .first()
        .unwrap()
        .key
        .clone();

    type_text(&harness, &done_key.to_lowercase());
    after_pause(&harness);
    answered(&harness);

    let clause = format!("(key = {done_key} OR text ~ ");
    assert!(open_jqls(&fake).pop().unwrap().contains(&clause));
    assert!(done_jqls(&fake).pop().unwrap().contains(&clause));
    assert_eq!(
        shown_group(&harness, ListKind::Done)
            .unwrap()
            .rows
            .first()
            .unwrap()
            .key,
        done_key
    );
    assert!(
        group_views(&harness)
            .iter()
            .filter(|group| group.list != j4m_core::snapshot::ListId::Issues(ListKind::Done))
            .all(|group| group.rows.iter().all(|row| row.key != done_key))
    );
}
