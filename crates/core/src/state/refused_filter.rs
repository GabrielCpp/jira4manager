#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineSource {
    Filters,
    People,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusedLine {
    message: Option<String>,
    source: Option<LineSource>,
    announcements: u64,
}

impl RefusedLine {
    pub fn raise(&mut self, source: LineSource, message: String) {
        self.message = Some(message);
        self.source = Some(source);
        self.announcements += 1;
    }

    pub fn clear(&mut self, source: LineSource) {
        if self.source == Some(source) {
            self.forget();
        }
    }

    pub fn forget(&mut self) {
        self.message = None;
        self.source = None;
    }

    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[must_use]
    pub fn source(&self) -> Option<LineSource> {
        self.source
    }

    #[must_use]
    pub fn announcement(&self) -> u64 {
        self.announcements
    }
}

#[cfg(test)]
mod tests {
    use super::{LineSource, RefusedLine};

    #[test]
    fn a_raised_line_holds_its_message_and_counts_one_announcement() {
        let mut line = RefusedLine::default();
        assert_eq!(line.message(), None);
        line.raise(LineSource::Filters, "first".to_owned());
        assert_eq!((line.message(), line.announcement()), (Some("first"), 1));
    }

    #[test]
    fn a_second_refusal_with_the_same_message_announces_again() {
        let mut line = RefusedLine::default();
        line.raise(LineSource::Filters, "same".to_owned());
        line.raise(LineSource::Filters, "same".to_owned());
        assert_eq!((line.message(), line.announcement()), (Some("same"), 2));
    }

    #[test]
    fn a_cleared_line_keeps_the_count_so_a_later_line_has_a_new_announcement() {
        let mut line = RefusedLine::default();
        line.raise(LineSource::Filters, "one".to_owned());
        line.clear(LineSource::Filters);
        assert_eq!(line.message(), None);
        line.raise(LineSource::Filters, "one".to_owned());
        assert_eq!(line.announcement(), 2);
    }

    #[test]
    fn a_source_clears_only_its_own_line() {
        let mut line = RefusedLine::default();
        line.raise(LineSource::People, "people".to_owned());
        line.clear(LineSource::Filters);
        assert_eq!(line.message(), Some("people"));
        assert_eq!(line.source(), Some(LineSource::People));
        line.clear(LineSource::People);
        assert_eq!(line.message(), None);
    }

    #[test]
    fn either_source_replaces_the_line_of_the_other() {
        let mut line = RefusedLine::default();
        line.raise(LineSource::People, "people".to_owned());
        line.raise(LineSource::Filters, "filters".to_owned());
        assert_eq!(line.message(), Some("filters"));
        assert_eq!(line.source(), Some(LineSource::Filters));
        line.raise(LineSource::People, "again".to_owned());
        assert_eq!(line.source(), Some(LineSource::People));
    }

    #[test]
    fn forgetting_ends_a_line_of_any_source() {
        let mut line = RefusedLine::default();
        line.raise(LineSource::People, "people".to_owned());
        line.forget();
        assert_eq!(line.message(), None);
        assert_eq!(line.source(), None);
    }
}
