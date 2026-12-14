use jira_api::words;

const ONE_BACKSLASH: &[char] = &['\\', '"'];
const TWO_BACKSLASHES: &[char] = &[
    '+', '-', '&', '|', '!', '(', ')', '{', '}', '[', ']', '^', '~', '*', '?', ':', '/',
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchText {
    text: String,
    open: bool,
    key: Option<String>,
}

impl SearchText {
    #[must_use]
    pub fn read(typed: &str) -> Option<Self> {
        let text = typed.trim();
        if !text.chars().any(char::is_alphanumeric) {
            return None;
        }
        Some(Self {
            key: key_of(text),
            open: !typed.ends_with(char::is_whitespace),
            text: text.to_owned(),
        })
    }

    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    #[must_use]
    pub fn without_key(&self) -> Self {
        Self {
            key: None,
            ..self.clone()
        }
    }

    #[must_use]
    pub fn clause(&self) -> String {
        let words: Vec<&str> = self
            .text
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphanumeric))
            .collect();
        let last = words.len().saturating_sub(1);
        let clauses: Vec<String> = words
            .iter()
            .enumerate()
            .map(|(at, word)| {
                let star = if at == last && self.open { "*" } else { "" };
                format!("text ~ \"{}{star}\"", escaped(word))
            })
            .collect();
        match &self.key {
            Some(key) => format!("(key = {key} OR {})", clauses.join(" AND ")),
            None => clauses.join(" AND "),
        }
    }

    #[must_use]
    pub fn matches(&self, key: &str, summary: &str) -> bool {
        if self.key.as_deref().is_some_and(|own| own == key) {
            return true;
        }
        let held: Vec<String> = words(summary).collect();
        let wanted: Vec<String> = words(&self.text).collect();
        let last = wanted.len().saturating_sub(1);
        wanted.iter().enumerate().all(|(at, word)| {
            held.iter().any(|have| {
                if at == last && self.open {
                    have.starts_with(word.as_str())
                } else {
                    have == word
                }
            })
        })
    }
}

fn escaped(word: &str) -> String {
    word.chars().fold(String::new(), |mut out, c| {
        if ONE_BACKSLASH.contains(&c) {
            out.push('\\');
        } else if TWO_BACKSLASHES.contains(&c) {
            out.push_str("\\\\");
        }
        out.push(c);
        out
    })
}

fn key_of(text: &str) -> Option<String> {
    let (project, number) = text.split_once('-')?;
    let mut chars = project.chars();
    let named = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    let numbered = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    (named && numbered).then(|| text.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::SearchText;

    fn clause(typed: &str) -> Option<String> {
        SearchText::read(typed).map(|text| text.clause())
    }

    #[test]
    fn a_text_with_no_letter_or_digit_has_nothing_to_search() {
        for typed in ["", "   ", "\"", "\" \"", "-()", "\\"] {
            assert_eq!(clause(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn the_last_word_is_begun_unless_the_text_ends_in_a_space() {
        assert_eq!(
            clause("export time").as_deref(),
            Some("text ~ \"export\" AND text ~ \"time*\"")
        );
        assert_eq!(
            clause("  export time ").as_deref(),
            Some("text ~ \"export\" AND text ~ \"time\"")
        );
        assert_eq!(clause("a").as_deref(), Some("text ~ \"a*\""));
    }

    #[test]
    fn a_quote_and_a_backslash_go_behind_one_backslash() {
        assert_eq!(
            clause("export \"times").as_deref(),
            Some("text ~ \"export\" AND text ~ \"\\\"times*\"")
        );
        assert_eq!(clause("a\\b").as_deref(), Some("text ~ \"a\\\\b*\""));
    }

    #[test]
    fn every_operator_character_goes_behind_two_backslashes() {
        for operator in "+-&|!(){}[]^~*?:/".chars() {
            let typed = format!("a{operator}b");
            assert_eq!(
                clause(&typed),
                Some(format!("text ~ \"a\\\\{operator}b*\"")),
                "{operator}"
            );
        }
    }

    #[test]
    fn a_wildcard_never_sits_inside_a_phrase() {
        for typed in ["export time", "a b c", "export \"times", "x-y z"] {
            let clause = clause(typed).unwrap();
            for part in clause.split(" AND ") {
                let quoted = part.strip_prefix("text ~ \"").unwrap();
                assert!(!quoted.contains(' '), "{clause}");
            }
        }
        assert_eq!(
            clause("export - time").as_deref(),
            Some("text ~ \"export\" AND text ~ \"time*\"")
        );
    }

    #[test]
    fn letters_outside_ascii_count_as_letters() {
        assert_eq!(clause("été").as_deref(), Some("text ~ \"été*\""));
        assert_eq!(clause("日本").as_deref(), Some("text ~ \"日本*\""));
    }

    #[test]
    fn a_whole_text_that_reads_as_a_key_adds_the_key_clause_in_upper_case() {
        assert_eq!(
            clause("CASE-812").as_deref(),
            Some("(key = CASE-812 OR text ~ \"CASE\\\\-812*\")")
        );
        assert_eq!(
            clause("case-812").as_deref(),
            Some("(key = CASE-812 OR text ~ \"case\\\\-812*\")")
        );
        assert_eq!(
            SearchText::read("a_1-7").and_then(|text| text.key().map(str::to_owned)),
            Some("A_1-7".to_owned())
        );
    }

    #[test]
    fn a_key_with_other_words_or_no_number_is_words() {
        for typed in ["CASE-812 retry", "CASE-", "-812", "1A-3", "CASE-8a"] {
            assert_eq!(SearchText::read(typed).unwrap().key(), None, "{typed}");
        }
    }

    #[test]
    fn words_outside_ascii_are_never_read_as_a_key() {
        for typed in ["straße-1", "été-2", "日本-3", "ßß-10", "ÀB-4"] {
            let text = SearchText::read(typed).unwrap();
            assert_eq!(text.key(), None, "{typed}");
            assert!(!text.clause().contains("key ="), "{typed}");
        }
    }

    #[test]
    fn a_row_matches_by_its_key_or_by_whole_words_with_the_last_one_begun() {
        let text = SearchText::read("export time").unwrap();
        assert!(text.matches("CASE-1", "Export timeout on the report"));
        assert!(!text.matches("CASE-1", "Exporter timeout"));
        assert!(!text.matches("CASE-1", "Export"));
        let closed = SearchText::read("export time ").unwrap();
        assert!(!closed.matches("CASE-1", "Export timeout"));
        let key = SearchText::read("CASE-812").unwrap();
        assert!(key.matches("CASE-812", "Anything"));
        assert!(key.matches("CASE-9", "Follow-up to CASE-812: raise"));
        assert!(!key.matches("CASE-9", "Other"));
    }
}
