use j4m_core::snapshot::SectionView;
use j4m_core::test_support::{CoreHarness, backlog_sections, section_keys};
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::{BacklogMix, backlog_mix};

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
