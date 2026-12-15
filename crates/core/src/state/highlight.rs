#[must_use]
pub fn step(len: usize, at: Option<usize>, down: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (at, down) {
        (Some(at), true) => (at + 1).min(len - 1),
        (Some(at), false) => at.saturating_sub(1),
        (None, _) => 0,
    })
}

#[must_use]
pub fn moved(tokens: &[String], current: Option<&str>, down: bool) -> Option<String> {
    let at = current.and_then(|token| tokens.iter().position(|own| own == token));
    step(tokens.len(), at, down)
        .and_then(|next| tokens.get(next))
        .cloned()
}

#[must_use]
pub fn settle(tokens: &[String], current: Option<&str>) -> Option<String> {
    current
        .filter(|token| tokens.iter().any(|own| own == token))
        .or_else(|| tokens.first().map(String::as_str))
        .map(str::to_owned)
}

#[must_use]
pub fn after(tokens: &[String], removed: &str) -> Option<String> {
    let at = tokens.iter().position(|own| own == removed)?;
    tokens
        .get(at + 1)
        .or_else(|| at.checked_sub(1).and_then(|before| tokens.get(before)))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_clamps_at_both_ends_and_starts_on_the_first_row() {
        assert_eq!(step(0, None, true), None);
        assert_eq!(step(3, None, true), Some(0));
        assert_eq!(step(3, None, false), Some(0));
        assert_eq!(step(3, Some(0), false), Some(0));
        assert_eq!(step(3, Some(1), true), Some(2));
        assert_eq!(step(3, Some(2), true), Some(2));
    }

    #[test]
    fn a_move_goes_from_the_current_token_and_starts_on_the_first() {
        let tokens = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(moved(&tokens, Some("a"), true).as_deref(), Some("b"));
        assert_eq!(moved(&tokens, Some("b"), true).as_deref(), Some("b"));
        assert_eq!(moved(&tokens, Some("z"), false).as_deref(), Some("a"));
        assert_eq!(moved(&[], None, true), None);
    }

    #[test]
    fn settle_keeps_a_shown_token_and_falls_back_to_the_first() {
        let tokens = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(settle(&tokens, Some("b")).as_deref(), Some("b"));
        assert_eq!(settle(&tokens, Some("z")).as_deref(), Some("a"));
        assert_eq!(settle(&tokens, None).as_deref(), Some("a"));
        assert_eq!(settle(&[], Some("a")), None);
    }

    #[test]
    fn after_a_removal_the_next_row_leads_then_the_one_before() {
        let tokens = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        assert_eq!(after(&tokens, "b").as_deref(), Some("c"));
        assert_eq!(after(&tokens, "c").as_deref(), Some("b"));
        assert_eq!(after(&tokens, "a").as_deref(), Some("b"));
        assert_eq!(after(&tokens[..1], "a"), None);
        assert_eq!(after(&tokens, "z"), None);
    }
}
