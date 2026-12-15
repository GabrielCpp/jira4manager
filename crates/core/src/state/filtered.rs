use crate::state::issue_filter::IssueFilter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtered<Q> {
    pub list: Q,
    pub filter: IssueFilter,
}

impl<Q: Clone> Filtered<Q> {
    #[must_use]
    pub fn new(list: Q, filter: IssueFilter) -> Self {
        Self { list, filter }
    }

    #[must_use]
    pub fn without_key(&self) -> Option<Self> {
        self.filter
            .without_key()
            .map(|filter| Self::new(self.list.clone(), filter))
    }
}
