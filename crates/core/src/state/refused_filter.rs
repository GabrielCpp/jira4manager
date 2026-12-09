use crate::jql::ListQuery;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusedLine {
    message: Option<String>,
    query: Option<ListQuery>,
    announcements: u64,
}

impl RefusedLine {
    pub fn raise(&mut self, message: String, query: ListQuery) {
        self.message = Some(message);
        self.query = Some(query);
        self.announcements += 1;
    }

    pub fn clear(&mut self) {
        self.message = None;
        self.query = None;
    }

    pub fn retire_unless_for(&mut self, query: &ListQuery) {
        if self.query.as_ref() != Some(query) {
            self.clear();
        }
    }

    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[must_use]
    pub fn announcement(&self) -> u64 {
        self.announcements
    }
}

#[cfg(test)]
mod tests {
    use super::RefusedLine;
    use crate::jql::ListQuery;
    use crate::state::groups::GroupKind;

    fn query(text: &str) -> ListQuery {
        ListQuery::of(GroupKind::ToDo, "ACME", &[], None, text)
    }

    #[test]
    fn a_raised_line_holds_its_message_and_counts_one_announcement() {
        let mut line = RefusedLine::default();
        assert_eq!(line.message(), None);
        line.raise("first".to_owned(), query("a"));
        assert_eq!((line.message(), line.announcement()), (Some("first"), 1));
    }

    #[test]
    fn a_second_refusal_with_the_same_message_announces_again() {
        let mut line = RefusedLine::default();
        line.raise("same".to_owned(), query("a"));
        line.raise("same".to_owned(), query("a"));
        assert_eq!((line.message(), line.announcement()), (Some("same"), 2));
    }

    #[test]
    fn a_cleared_line_keeps_the_count_so_a_later_line_has_a_new_announcement() {
        let mut line = RefusedLine::default();
        line.raise("one".to_owned(), query("a"));
        line.clear();
        assert_eq!(line.message(), None);
        line.raise("one".to_owned(), query("a"));
        assert_eq!(line.announcement(), 2);
    }

    #[test]
    fn a_line_retires_for_another_query_and_stays_for_its_own() {
        let mut line = RefusedLine::default();
        line.raise("no".to_owned(), query("a"));

        line.retire_unless_for(&query("a"));
        assert_eq!(line.message(), Some("no"));
        line.retire_unless_for(&query("b"));
        assert_eq!(line.message(), None);
    }
}
