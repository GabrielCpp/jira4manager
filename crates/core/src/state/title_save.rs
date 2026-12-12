use super::in_flight::Confirm;
use super::issue_list::RowPatch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleSave {
    pub prior: String,
    pub pending: String,
    pub confirmed_at: Option<i64>,
}

impl Confirm for TitleSave {
    fn confirm(&mut self, at: i64) {
        self.confirmed_at = Some(at);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub patch: RowPatch,
    pub after: u64,
}

impl Kept {
    #[must_use]
    pub fn merged_since(ends: &[Kept], asked: u64) -> Option<RowPatch> {
        let mut later = ends.iter().filter(|end| end.after >= asked).peekable();
        later.peek()?;
        let mut patch = RowPatch::default();
        for end in later {
            patch.merge(&end.patch);
        }
        Some(patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleEdit {
    pub revision: u64,
    pub required: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneTitle {
    pub edit: Option<TitleEdit>,
    pub kept: bool,
    pub reread: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enter {
    Required,
    Unchanged,
    Changed(String),
}

#[must_use]
pub fn judge(typed: &str, shown: &str) -> Enter {
    let one_line = typed.replace(['\r', '\n'], "");
    let trimmed = one_line.trim();
    if trimmed.is_empty() {
        Enter::Required
    } else if trimmed == shown.trim() {
        Enter::Unchanged
    } else {
        Enter::Changed(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{Enter, judge};

    fn changed(text: &str) -> Enter {
        Enter::Changed(text.to_owned())
    }

    #[test]
    fn the_text_is_judged_after_the_outer_spaces_and_line_breaks_are_dropped() {
        let cases = [
            ("Fix login", Enter::Unchanged),
            ("Fix login ", Enter::Unchanged),
            (" Fix login", Enter::Unchanged),
            ("\tFix login\u{a0}", Enter::Unchanged),
            ("Fix login page", changed("Fix login page")),
            ("  Fix login page  ", changed("Fix login page")),
            ("fix login", changed("fix login")),
            ("Fix  login", changed("Fix  login")),
            ("Fix\nlogin", changed("Fixlogin")),
            ("Fix\r\nlogin", changed("Fixlogin")),
            ("", Enter::Required),
            ("   ", Enter::Required),
            ("\t", Enter::Required),
        ];
        for (typed, expected) in cases {
            assert_eq!(judge(typed, "Fix login"), expected, "typed {typed:?}");
        }
    }

    #[test]
    fn a_shown_title_that_jira_keeps_with_outer_spaces_is_unchanged_untouched() {
        assert_eq!(judge("  Fix login ", "  Fix login "), Enter::Unchanged);
    }
}
