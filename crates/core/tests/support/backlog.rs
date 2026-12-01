use j4m_core::Intent;
use j4m_core::copy;
use j4m_core::snapshot::{BoardIntent, MoveMenuView, RowView, SectionKey, SectionView};
use j4m_core::test_support::{
    CoreHarness, backlog_loaded, backlog_open, backlog_sections, backlog_view, board_loaded,
    drawn_section, project_open, section_keys, show_backlog, show_board, tab_label,
};
use jira_api::fake::scenarios::{BacklogMix, backlog_mix, set_boards, single_active};
use jira_api::fake::{BoardDef, Call, FakeJira};

use super::count;

pub fn mix_world() -> (FakeJira, BacklogMix) {
    let fake = FakeJira::mockup_world();
    let mix = backlog_mix(&fake);
    (fake, mix)
}

pub fn mix_sections(mix: &BacklogMix) -> Vec<(String, Vec<String>)> {
    vec![
        ("Sprint 14".to_owned(), mix.keys[..5].to_vec()),
        (
            "Sprint 15".to_owned(),
            vec![mix.keys[5].clone(), mix.working.clone()],
        ),
        ("Sprint 16".to_owned(), Vec::new()),
        ("Backlog".to_owned(), vec![mix.keys[6].clone()]),
    ]
}

pub fn drawn(harness: &CoreHarness) -> Vec<(String, Vec<String>)> {
    section_keys(&backlog_sections(harness))
}

pub fn counts(section: &SectionView) -> Vec<&str> {
    section
        .counts
        .iter()
        .map(|held| held.count.as_str())
        .collect()
}

pub fn opened() -> (FakeJira, BacklogMix, CoreHarness) {
    let (fake, mix) = mix_world();
    let harness = backlog_open(&fake, "CASE");
    fake.clear_requests();
    (fake, mix, harness)
}

pub fn intent(harness: &CoreHarness, intent: BoardIntent) {
    harness.send(Intent::Board(intent));
}

pub fn toggle(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::ToggleSelect {
            key: key.to_owned(),
        },
    );
}

pub fn range(harness: &CoreHarness, key: &str) {
    intent(
        harness,
        BoardIntent::RangeSelect {
            key: key.to_owned(),
        },
    );
}

pub fn move_to(harness: &CoreHarness, key: &str, to: SectionKey) {
    intent(
        harness,
        BoardIntent::MoveRow {
            key: key.to_owned(),
            to,
        },
    );
}

pub fn menu(harness: &CoreHarness) -> Option<MoveMenuView> {
    backlog_view(harness).menu
}

pub fn items(harness: &CoreHarness) -> Vec<(String, String)> {
    menu(harness)
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.name, item.detail))
        .collect()
}

pub fn offered(names: &[(&str, &str)]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|(name, detail)| ((*name).to_owned(), (*detail).to_owned()))
        .collect()
}

pub fn row(harness: &CoreHarness, key: &str) -> RowView {
    backlog_sections(harness)
        .into_iter()
        .flat_map(|section| section.rows)
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("no row {key}"))
}

pub fn tallies(section: &SectionView) -> (String, String) {
    (counts(section).join(" "), section.count_text.clone())
}

pub fn tally(harness: &CoreHarness, name: &str) -> (String, String) {
    tallies(&drawn_section(harness, name))
}

pub fn text(counts: &str, total: &str) -> (String, String) {
    (counts.to_owned(), total.to_owned())
}

pub fn moves(harness: &CoreHarness) -> usize {
    count(harness, Call::MoveToSprint) + count(harness, Call::MoveToBacklog)
}

pub fn assert_backlog_emptied(harness: &CoreHarness) {
    assert_eq!(tally(harness, "Backlog"), text("0 0 0", "0 issues"));
    assert_eq!(
        drawn_section(harness, "Backlog").empty.as_deref(),
        Some(copy::BACKLOG_EMPTY)
    );
    assert_eq!(tab_label(harness).as_deref(), Some("Backlog, 0"));
}

pub fn single_active_after_the_board() -> (FakeJira, BacklogMix, CoreHarness) {
    let (fake, mix) = mix_world();
    single_active(&fake, &mix);
    let harness = project_open(&fake, "CASE");
    show_board(&harness);
    board_loaded(&harness);
    show_backlog(&harness);
    backlog_loaded(&harness);
    (fake, mix, harness)
}

pub fn two_board_world() -> (FakeJira, BacklogMix) {
    let (fake, mix) = mix_world();
    let first = fake.with_world(|world| world.board_def(1)).unwrap();
    let other = BoardDef::new(7, "Other board", "scrum", &[("To Do", &["10001"])]);
    set_boards(&fake, "CASE", vec![first, other]);
    (fake, mix)
}
