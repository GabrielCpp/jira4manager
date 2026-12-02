#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    IssueRow(String),
    RowChip(String),
    EpicRow(String),
    BoardCard(String),
    CardChip(String),
    BacklogRow(String),
    BacklogChip(String),
    Palette { origin: String, row: String },
}

impl Start {
    #[must_use]
    pub fn row(&self) -> &str {
        match self {
            Self::IssueRow(row)
            | Self::RowChip(row)
            | Self::EpicRow(row)
            | Self::BoardCard(row)
            | Self::CardChip(row)
            | Self::BacklogRow(row)
            | Self::BacklogChip(row)
            | Self::Palette { row, .. } => row,
        }
    }

    #[must_use]
    pub fn control_id(&self) -> String {
        match self {
            Self::IssueRow(row) => format!("issue-{row}"),
            Self::RowChip(row) => format!("issue-{row}-epic"),
            Self::EpicRow(row) => format!("epic-{row}"),
            Self::BoardCard(row) => format!("card-{row}"),
            Self::CardChip(row) => format!("card-{row}-epic"),
            Self::BacklogRow(row) => format!("backlog-row-{row}"),
            Self::BacklogChip(row) => format!("backlog-row-{row}-epic"),
            Self::Palette { origin, .. } => origin.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Navigation {
    pub start: Start,
    pub navigated: bool,
    pub serial: u64,
}

#[must_use]
pub fn project_of(key: &str) -> Option<&str> {
    key.rsplit_once('-')
        .map(|(project, _)| project)
        .filter(|project| !project.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keys_project_is_the_text_before_its_last_dash() {
        for (key, project) in [
            ("CASE-12", Some("CASE")),
            ("CASE1-3", Some("CASE1")),
            ("MY-TEAM-7", Some("MY-TEAM")),
            ("nodash", None),
            ("-7", None),
        ] {
            assert_eq!(project_of(key), project, "{key}");
        }
    }

    #[test]
    fn each_start_names_its_control() {
        let row = "CASE-2".to_string();
        for (start, control) in [
            (Start::IssueRow(row.clone()), "issue-CASE-2"),
            (Start::RowChip(row.clone()), "issue-CASE-2-epic"),
            (Start::EpicRow(row.clone()), "epic-CASE-2"),
            (Start::BoardCard(row.clone()), "card-CASE-2"),
            (Start::CardChip(row.clone()), "card-CASE-2-epic"),
            (Start::BacklogRow(row.clone()), "backlog-row-CASE-2"),
            (Start::BacklogChip(row.clone()), "backlog-row-CASE-2-epic"),
            (
                Start::Palette {
                    origin: "filter-box".to_owned(),
                    row: row.clone(),
                },
                "filter-box",
            ),
        ] {
            assert_eq!(start.control_id(), control);
            assert_eq!(start.row(), "CASE-2");
        }
    }
}
