#![allow(clippy::unwrap_used)]

mod support;

use adf::{from_markdown, to_markdown};
use serde_json::{Value, json};
use support::{hard_break, marked, parts_doc, text};

fn normalised(document: &Value) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for node in document["content"][0]["content"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let text = node["text"]
            .as_str()
            .unwrap_or(node["type"].as_str().unwrap());
        let mut marks: Vec<String> = node["marks"]
            .as_array()
            .into_iter()
            .flatten()
            .map(Value::to_string)
            .collect();
        marks.sort();
        match found.last_mut() {
            Some((held, held_marks)) if *held_marks == marks => held.push_str(text),
            _ => found.push((text.to_owned(), marks)),
        }
    }
    found
}

fn assert_marks_read_back_over_blanks(paragraphs: Vec<Vec<Value>>) {
    assert_marks_read_back_as(paragraphs.into_iter().map(|parts| {
        let expected = parts
            .iter()
            .map(|part| match part["text"].as_str() {
                Some(value) if value.trim().is_empty() => text(value),
                _ => part.clone(),
            })
            .collect();
        (parts, expected)
    }));
}

fn assert_marks_read_back(paragraphs: impl IntoIterator<Item = Vec<Value>>) {
    assert_marks_read_back_as(paragraphs.into_iter().map(|parts| (parts.clone(), parts)));
}

fn assert_marks_read_back_as(pairs: impl IntoIterator<Item = (Vec<Value>, Vec<Value>)>) {
    let mut count = 0;
    let mut changed = Vec::new();
    for (parts, expected) in pairs {
        let document = parts_doc(parts);
        let written = to_markdown(Some(&document)).unwrap();
        let read = from_markdown(&written).unwrap();
        count += 1;
        if read["content"].as_array().unwrap().len() != 1
            || read["content"][0]["type"] != "paragraph"
            || normalised(&read) != normalised(&parts_doc(expected))
        {
            changed.push(format!("{written:?} from {document}"));
        }
    }
    let examples: Vec<&String> = changed.iter().step_by(changed.len() / 12 + 1).collect();
    assert!(
        changed.is_empty(),
        "{} of {count} changed: {examples:#?}",
        changed.len()
    );
}

const MARK_SETS: [&[&str]; 20] = [
    &[],
    &["strong"],
    &["em"],
    &["strike"],
    &["code"],
    &["link"],
    &["strong", "em"],
    &["em", "strong"],
    &["strong", "strike"],
    &["strike", "strong"],
    &["em", "strike"],
    &["strike", "em"],
    &["strong", "em", "strike"],
    &["strike", "em", "strong"],
    &["link", "strong"],
    &["em", "link"],
    &["strike", "link"],
    &["code", "link"],
    &["code", "strong"],
    &["strike", "code", "em"],
];

fn wearing(value: &str, marks: &[&str]) -> Value {
    if marks.is_empty() {
        return text(value);
    }
    let mut node = marked(value, marks);
    for mark in node["marks"].as_array_mut().unwrap() {
        if mark["type"] == "link" {
            mark["attrs"] = json!({ "href": "u" });
        }
    }
    node
}

fn runs(sets: &[&[&str]], bodies: &[&str], length: u32) -> Vec<Vec<Value>> {
    let pieces: Vec<Value> = sets
        .iter()
        .flat_map(|marks| bodies.iter().map(|body| wearing(body, marks)))
        .collect();
    (0..length).fold(vec![Vec::new()], |found, _| {
        found
            .iter()
            .flat_map(|run: &Vec<Value>| {
                pieces.iter().map(|piece| {
                    let mut longer = run.clone();
                    longer.push(piece.clone());
                    longer
                })
            })
            .collect()
    })
}

fn between(runs: Vec<Vec<Value>>) -> impl Iterator<Item = Vec<Value>> {
    runs.into_iter().flat_map(|run| {
        [("", ""), ("x", ""), ("", "y"), ("x", "y"), (".", "!")].map(|(before, after)| {
            let mut parts = run.clone();
            if !before.is_empty() {
                parts.insert(0, text(before));
            }
            if !after.is_empty() {
                parts.push(text(after));
            }
            parts
        })
    })
}

#[test]
fn the_reported_runs_of_marks_read_back() {
    assert_marks_read_back([
        vec![text("See"), wearing("this", &["strike", "strong"])],
        vec![text("pre"), wearing("x", &["strong", "em"])],
        vec![wearing("Note", &["strong"]), wearing("(optional)", &["em"])],
        vec![wearing("one", &["strike"]), wearing("(b)", &["strong"])],
    ]);
}

#[test]
fn every_pair_of_unspaced_mark_sets_reads_back() {
    assert_marks_read_back(between(runs(&MARK_SETS, &["a", "(b)"], 2)));
}

#[test]
fn every_three_unspaced_mark_sets_read_back() {
    let nesting: [&[&str]; 6] = [
        &[],
        &["strong"],
        &["em"],
        &["strike"],
        &["strong", "em"],
        &["em", "strong"],
    ];
    assert_marks_read_back(between(runs(&nesting, &["a", "(b)"], 3)));
}

#[test]
fn marks_beside_letters_of_every_class_read_back() {
    let bodies = [
        "é", "e\u{301}", "\u{200d}", "中", "✓", "…", "Ⓐ", "1", "~", "*", "_", "!", "&",
    ];
    let sets: [&[&str]; 4] = [&[], &["strong"], &["strike", "em"], &["link"]];
    assert_marks_read_back(between(runs(&sets, &bodies, 2)));
}

#[test]
fn a_mark_closes_at_a_hard_break_that_blank_text_follows() {
    let blank = ["\n", " ", "\u{a0}"];
    let mut paragraphs = Vec::new();
    for marks in [&["strong"][..], &["em"], &["strike"], &["strong", "em"]] {
        for blank in blank {
            paragraphs.push(vec![
                marked("(a)", marks),
                hard_break(),
                marked(blank, marks),
            ]);
            paragraphs.push(vec![
                marked("a", marks),
                hard_break(),
                marked(blank, marks),
                text("b"),
            ]);
        }
    }
    assert_marks_read_back_over_blanks(paragraphs);
}
