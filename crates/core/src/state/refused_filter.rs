#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusedLine {
    message: Option<String>,
    announcements: u64,
}

impl RefusedLine {
    pub fn raise(&mut self, message: String) {
        self.message = Some(message);
        self.announcements += 1;
    }

    pub fn clear(&mut self) {
        self.message = None;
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

    #[test]
    fn a_raised_line_holds_its_message_and_counts_one_announcement() {
        let mut line = RefusedLine::default();
        assert_eq!(line.message(), None);
        line.raise("first".to_owned());
        assert_eq!((line.message(), line.announcement()), (Some("first"), 1));
    }

    #[test]
    fn a_second_refusal_with_the_same_message_announces_again() {
        let mut line = RefusedLine::default();
        line.raise("same".to_owned());
        line.raise("same".to_owned());
        assert_eq!((line.message(), line.announcement()), (Some("same"), 2));
    }

    #[test]
    fn a_cleared_line_keeps_the_count_so_a_later_line_has_a_new_announcement() {
        let mut line = RefusedLine::default();
        line.raise("one".to_owned());
        line.clear();
        assert_eq!(line.message(), None);
        line.raise("one".to_owned());
        assert_eq!(line.announcement(), 2);
    }
}
