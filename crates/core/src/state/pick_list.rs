use jira_api::{IssueRow, Person, Sprint};

use crate::copy;
use crate::state::field_kind::FieldKind;
use crate::state::field_value::Pick;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickWhat {
    Assignable {
        project: String,
        issue: Option<String>,
        text: Option<String>,
    },
    People {
        text: String,
    },
    Labels,
    Epics {
        project: String,
        types: Option<Vec<String>>,
    },
    Sprints {
        project: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickRead {
    pub serial: u64,
    pub what: PickWhat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickAnswer {
    Picks(Vec<Pick>),
    Sprints(Vec<Sprint>),
    NoBoard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rows {
    Screen,
    Loading,
    Hint,
    Ready(Vec<Pick>),
    Failed(String),
    NoBoard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Screen,
    Assignable,
    People,
    Labels,
    Epics,
    Sprints,
}

impl Source {
    #[must_use]
    pub fn of(kind: FieldKind, assignee: bool) -> Self {
        match kind {
            FieldKind::Person if assignee => Self::Assignable,
            FieldKind::Person | FieldKind::People => Self::People,
            FieldKind::Labels => Self::Labels,
            FieldKind::Parent => Self::Epics,
            FieldKind::Sprint => Self::Sprints,
            _ => Self::Screen,
        }
    }

    #[must_use]
    pub const fn reads_by_text(self) -> bool {
        matches!(self, Self::Assignable | Self::People)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelRows {
    pub rows: Vec<Pick>,
    pub create: Option<String>,
    pub spaces: bool,
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

#[must_use]
pub fn label_rows(read: &[Pick], ticked: &[Pick], typed: &str) -> LabelRows {
    if typed.contains(char::is_whitespace) {
        return LabelRows {
            rows: Vec::new(),
            create: None,
            spaces: true,
        };
    }
    let needle = lower(typed);
    let mut rows: Vec<Pick> = ticked
        .iter()
        .filter(|pick| !read.iter().any(|own| own.token == pick.token))
        .filter(|pick| lower(&pick.token).contains(&needle))
        .cloned()
        .collect();
    let mut listed: Vec<Pick> = read
        .iter()
        .filter(|pick| lower(&pick.token).contains(&needle))
        .cloned()
        .collect();
    listed.sort_by(|a, b| {
        lower(&a.token)
            .cmp(&lower(&b.token))
            .then_with(|| a.token.cmp(&b.token))
    });
    rows.extend(listed);
    let create = (!typed.is_empty() && !rows.iter().any(|pick| pick.token == typed))
        .then(|| typed.to_owned());
    LabelRows {
        rows,
        create,
        spaces: false,
    }
}

#[must_use]
pub fn narrow(picks: &[Pick], typed: &str) -> Vec<Pick> {
    let needle = lower(typed);
    picks
        .iter()
        .filter(|pick| lower(&pick.label).contains(&needle))
        .cloned()
        .collect()
}

#[must_use]
pub fn sprint_picks(sprints: &[Sprint]) -> Vec<Pick> {
    let pick = |sprint: &Sprint| Pick {
        token: sprint.id.to_string(),
        label: sprint.name.clone(),
        detail: (sprint.state == "active").then(|| copy::ACTIVE_SPRINT.to_owned()),
    };
    let active = sprints.iter().filter(|sprint| sprint.state == "active");
    let rest = sprints.iter().filter(|sprint| sprint.state != "active");
    active.chain(rest).map(pick).collect()
}

#[must_use]
pub fn people_picks(people: &[Person]) -> Vec<Pick> {
    people.iter().map(Pick::person).collect()
}

#[must_use]
pub fn label_picks(labels: &[String]) -> Vec<Pick> {
    labels.iter().map(|label| Pick::label(label)).collect()
}

#[must_use]
pub fn epic_picks(rows: &[IssueRow]) -> Vec<Pick> {
    rows.iter()
        .map(|row| Pick::epic(&row.key, &row.fields.summary))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(texts: &[&str]) -> Vec<Pick> {
        texts.iter().map(|text| Pick::label(text)).collect()
    }

    fn tokens(rows: &[Pick]) -> Vec<&str> {
        rows.iter().map(|pick| pick.token.as_str()).collect()
    }

    #[test]
    fn labels_come_alphabetical_without_regard_to_case() {
        let rows = label_rows(&picks(&["beta", "Alpha", "gamma", "Beta"]), &[], "");
        assert_eq!(tokens(&rows.rows), ["Alpha", "Beta", "beta", "gamma"]);
        assert_eq!(rows.create, None);
    }

    #[test]
    fn a_typed_text_no_label_equals_exactly_offers_create_even_beside_a_case_variant() {
        let rows = label_rows(&picks(&["bug"]), &[], "Bug");
        assert_eq!(tokens(&rows.rows), ["bug"]);
        assert_eq!(rows.create.as_deref(), Some("Bug"));
        let exact = label_rows(&picks(&["bug"]), &[], "bug");
        assert_eq!(exact.create, None);
    }

    #[test]
    fn a_ticked_label_the_site_lacks_leads_while_it_matches_and_ends_the_create_row() {
        let ticked = picks(&["Bug", "zeta"]);
        let rows = label_rows(&picks(&["bug"]), &ticked, "Bu");
        assert_eq!(tokens(&rows.rows), ["Bug", "bug"]);
        let exact = label_rows(&picks(&["bug"]), &ticked, "Bug");
        assert_eq!(exact.create, None);
        let all = label_rows(&picks(&["bug"]), &ticked, "");
        assert_eq!(tokens(&all.rows), ["Bug", "zeta", "bug"]);
    }

    #[test]
    fn a_typed_text_with_a_space_shows_only_the_spaces_note() {
        let rows = label_rows(&picks(&["bug"]), &picks(&["x"]), "two words");
        assert!(rows.spaces && rows.rows.is_empty() && rows.create.is_none());
    }

    #[test]
    fn typed_text_narrows_read_and_ticked_labels_by_a_substring_without_regard_to_case() {
        let read = picks(&["ui", "backend-xyz", "xyz-later", "audit"]);
        let ticked = picks(&["my-xyz"]);

        let xyz = label_rows(&read, &ticked, "xyz");
        assert_eq!(tokens(&xyz.rows), ["my-xyz", "backend-xyz", "xyz-later"]);
        assert_eq!(xyz.create.as_deref(), Some("xyz"));
        assert!(!xyz.spaces);

        let upper = label_rows(&read, &ticked, "UI");
        assert_eq!(tokens(&upper.rows), ["ui"]);
        assert_eq!(upper.create.as_deref(), Some("UI"));

        let all = label_rows(&read, &ticked, "");
        assert_eq!(
            tokens(&all.rows),
            ["my-xyz", "audit", "backend-xyz", "ui", "xyz-later"]
        );
        assert_eq!(all.create, None);
    }

    #[test]
    fn a_typed_text_with_a_space_over_a_substring_match_still_shows_only_the_spaces_note() {
        let read = picks(&["backend-xyz"]);
        let rows = label_rows(&read, &picks(&["my-xyz"]), "xyz ");
        assert_eq!(tokens(&rows.rows), Vec::<&str>::new());
        assert_eq!(rows.create, None);
        assert!(rows.spaces);
    }

    #[test]
    fn narrowing_is_a_substring_without_regard_to_case() {
        let epics = vec![
            Pick::epic("CASE-3", "Audit trail"),
            Pick::epic("CASE-9", "Intake form"),
        ];
        assert_eq!(tokens(&narrow(&epics, "AUD")), ["CASE-3"]);
        assert_eq!(tokens(&narrow(&epics, "case-9")), ["CASE-9"]);
        assert_eq!(tokens(&narrow(&epics, "")), ["CASE-3", "CASE-9"]);
        assert_eq!(tokens(&narrow(&epics, "zzz")), Vec::<&str>::new());
    }

    #[test]
    fn the_active_sprint_leads_marked_then_the_future_ones_in_jiras_order() {
        let sprint = |id: u64, name: &str, state: &str| Sprint {
            id,
            name: name.to_owned(),
            state: state.to_owned(),
            ..Sprint::default()
        };
        let rows = sprint_picks(&[
            sprint(16, "Sprint 16", "future"),
            sprint(14, "Sprint 14", "active"),
            sprint(15, "Sprint 15", "future"),
        ]);
        assert_eq!(tokens(&rows), ["14", "16", "15"]);
        assert_eq!(rows[0].detail.as_deref(), Some(copy::ACTIVE_SPRINT));
        assert_eq!(rows[1].detail, None);
    }

    #[test]
    fn an_epic_pick_holds_the_key_and_the_summary_apart() {
        let epic = Pick::epic("CASE-3", "Audit trail");
        assert_eq!(epic.label, "CASE-3 Audit trail");
        assert_eq!(epic.summary(), "Audit trail");
        assert_eq!(Pick::epic("CASE-4", "").label, "CASE-4");
    }

    #[test]
    fn a_person_pick_shows_the_email_else_eight_characters_of_the_account() {
        let with = Person {
            account_id: "acc-dana-1".to_owned(),
            display_name: "Dana Lee".to_owned(),
            email_address: Some("dana@x.test".to_owned()),
        };
        let without = Person {
            email_address: None,
            account_id: "712020:8c1f".to_owned(),
            ..with.clone()
        };
        assert_eq!(Pick::person(&with).detail.as_deref(), Some("dana@x.test"));
        assert_eq!(Pick::person(&without).detail.as_deref(), Some("712020:8"));
    }

    #[test]
    fn the_source_follows_the_kind_and_only_the_assignee_key_reads_assignable_people() {
        assert_eq!(Source::of(FieldKind::Person, true), Source::Assignable);
        assert_eq!(Source::of(FieldKind::Person, false), Source::People);
        assert_eq!(Source::of(FieldKind::People, false), Source::People);
        assert_eq!(Source::of(FieldKind::Components, false), Source::Screen);
        assert!(Source::Assignable.reads_by_text() && Source::People.reads_by_text());
        assert!(!Source::Labels.reads_by_text() && !Source::Epics.reads_by_text());
    }
}
