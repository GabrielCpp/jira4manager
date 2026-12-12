use j4m_core::Intent;
use j4m_core::snapshot::{ListView, PropertyControl, PropertyRow, Reading};
use j4m_core::test_support::{CoreHarness, TEST_TOKEN};
use jira_api::local_jira::Call;
use serde_json::Value;

use super::{pane_view, properties, requests_of, select};

pub fn reopen(harness: &CoreHarness, key: &str) {
    harness.send(Intent::ClosePane);
    select(harness, key);
    harness.send(Intent::ToggleEmptyFields);
}

pub fn named(harness: &CoreHarness, name: &str) -> PropertyRow {
    properties(harness)
        .rows
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("{name} is not in sight"))
}

pub fn id_of(harness: &CoreHarness, name: &str) -> String {
    named(harness, name).id
}

pub fn value(harness: &CoreHarness, name: &str) -> Reading {
    named(harness, name).value
}

pub fn text(value: &str) -> Reading {
    Reading::Text(value.to_owned())
}

pub fn saving(harness: &CoreHarness, name: &str) -> bool {
    named(harness, name).control == PropertyControl::Saving
}

pub fn open_field(harness: &CoreHarness, name: &str) {
    let key = pane_view(harness).key;
    harness.send(Intent::OpenProperty {
        key,
        field: id_of(harness, name),
    });
}

pub fn list(harness: &CoreHarness) -> ListView {
    *properties(harness)
        .list
        .unwrap_or_else(|| panic!("no list is open"))
}

pub fn list_labels(harness: &CoreHarness) -> Vec<String> {
    list(harness)
        .rows
        .into_iter()
        .map(|row| row.label)
        .collect()
}

pub fn token_of(harness: &CoreHarness, label: &str) -> String {
    list(harness)
        .rows
        .into_iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .token
}

pub fn choose(harness: &CoreHarness, label: &str) {
    harness.send(Intent::ChoosePropertyRow {
        token: token_of(harness, label),
    });
}

pub fn search(harness: &CoreHarness, text: &str) {
    harness.send(Intent::SetPropertySearch {
        text: text.to_owned(),
    });
}

pub fn pick(harness: &CoreHarness, name: &str, label: &str) {
    open_field(harness, name);
    choose(harness, label);
}

pub fn done(harness: &CoreHarness, name: &str) {
    harness.settle_until(|_| !saving(harness, name));
    assert!(!saving(harness, name), "the save of {name} did not end");
}

pub fn details(harness: &CoreHarness, call: Call) -> Vec<(String, String)> {
    requests_of(harness, call)
        .into_iter()
        .map(|request| (request.target, request.detail))
        .collect()
}

pub fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(target, detail)| ((*target).to_owned(), (*detail).to_owned()))
        .collect()
}

pub fn stored(harness: &CoreHarness, key: &str, field: &str) -> Value {
    let answer = harness
        .jira
        .with_world(|world| world.read_issue(key, Some(field), None))
        .unwrap();
    answer.body["fields"][field].clone()
}

pub fn assert_no_token(harness: &CoreHarness) {
    let published = harness.published();
    assert_ne!(published.len(), 0);
    for snapshot in published.into_iter().chain([harness.snapshot()]) {
        assert!(!format!("{snapshot:?}").contains(TEST_TOKEN));
    }
}
