use crate::state::search_text::SearchText;
use crate::state::value_filters::Picks;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueFilter {
    pub types: Vec<String>,
    pub text: Option<SearchText>,
    pub people: Picks,
}

impl IssueFilter {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.types.is_empty() && self.text.is_none() && self.people.is_empty()
    }

    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.text.as_ref().and_then(SearchText::key)
    }
}
