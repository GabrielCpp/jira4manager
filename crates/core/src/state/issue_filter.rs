use jira_api::IssueRow;

use crate::jql::value_clauses;
use crate::state::search_text::SearchText;
use crate::state::value_filters::Picks;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueFilter {
    pub types: Vec<String>,
    pub text: Option<SearchText>,
    pub picks: Picks,
}

impl IssueFilter {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.text.is_none() && self.picks.is_empty()
    }

    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.text.as_ref().and_then(SearchText::key)
    }

    #[must_use]
    pub fn without_key(&self) -> Option<Self> {
        let text = keyless(self.text.as_ref())?;
        Some(Self {
            text: Some(text),
            ..self.clone()
        })
    }

    #[must_use]
    pub fn clauses(&self) -> Vec<String> {
        filter_clauses(&self.types, &self.picks, self.text.as_ref())
    }

    #[must_use]
    pub fn admits(&self, row: &IssueRow, judge_text: bool) -> bool {
        let typed = self.types.is_empty()
            || row
                .fields
                .issuetype
                .as_ref()
                .is_some_and(|kind| self.types.contains(&kind.id));
        typed && admits_picks_and_text(&self.picks, self.text.as_ref(), row, judge_text)
    }
}

#[must_use]
pub fn keyless(text: Option<&SearchText>) -> Option<SearchText> {
    text.filter(|text| text.key().is_some())
        .map(SearchText::without_key)
}

#[must_use]
pub fn filter_clauses(types: &[String], picks: &Picks, text: Option<&SearchText>) -> Vec<String> {
    let mut clauses = Vec::new();
    if !types.is_empty() {
        clauses.push(format!("issuetype in ({})", types.join(", ")));
    }
    clauses.extend(value_clauses(picks));
    clauses.extend(text.map(SearchText::clause));
    clauses
}

#[must_use]
pub fn admits_picks_and_text(
    picks: &Picks,
    text: Option<&SearchText>,
    row: &IssueRow,
    judge_text: bool,
) -> bool {
    picks.passes(row)
        && (!judge_text || text.is_none_or(|text| text.matches(&row.key, &row.fields.summary)))
}
