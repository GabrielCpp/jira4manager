fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

#[must_use]
pub fn place(needle: &str, name: &str) -> Option<(usize, usize)> {
    let wanted: Vec<char> = needle.chars().collect();
    let first = *wanted.first()?;
    let letters: Vec<char> = name.chars().collect();
    let start = letters.iter().position(|letter| same(*letter, first))?;
    let mut last = start;
    let mut at = start + 1;
    for want in &wanted[1..] {
        let found = letters[at..]
            .iter()
            .position(|letter| same(*letter, *want))?;
        last = at + found;
        at = last + 1;
    }
    Some((start, last - start))
}

pub fn rank<'a, T>(text: &str, items: &'a [T], name: impl Fn(&T) -> String) -> Vec<&'a T> {
    let needle = text.trim();
    if needle.is_empty() {
        return items.iter().collect();
    }
    let mut found: Vec<((usize, usize), &T)> = items
        .iter()
        .filter_map(|item| place(needle, &name(item)).map(|spot| (spot, item)))
        .collect();
    found.sort_by_key(|(spot, _)| *spot);
    found.into_iter().map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_holds_every_character_in_order_matches_ignoring_case() {
        assert_eq!(place("boa", "Go to Board"), Some((6, 2)));
        assert_eq!(place("BOA", "Go to Board"), Some((6, 2)));
    }

    #[test]
    fn a_missing_or_misordered_character_matches_nothing() {
        assert_eq!(place("zzz", "Go to Board"), None);
        assert_eq!(place("boaz", "Go to Board"), None);
        assert_eq!(place("ob", "Go to Board"), Some((1, 5)));
        assert_eq!(place("adb", "Go to Board"), None);
    }

    #[test]
    fn the_earliest_first_hit_outranks_a_tighter_later_one() {
        assert_eq!(place("ep", "New epic"), Some((1, 4)));
        assert_eq!(place("ep", "Go to Epics"), Some((6, 1)));
        let names = ["Go to Epics", "New epic"];
        let ranked = rank("ep", &names, |name| (*name).to_owned());
        assert_eq!(ranked, vec![&"New epic", &"Go to Epics"]);
    }

    #[test]
    fn a_tie_keeps_the_order_given() {
        let names = [
            "Go to project",
            "Go to Issues",
            "Go to Epics",
            "Go to Board",
        ];
        let ranked = rank("go to", &names, |name| (*name).to_owned());
        assert_eq!(ranked, names.iter().collect::<Vec<_>>());
    }

    #[test]
    fn an_inner_space_must_appear_in_the_name_and_outer_spaces_are_trimmed() {
        let names = ["Go to Board", "Go to Backlog", "Switch theme"];
        let ranked = rank("go b", &names, |name| (*name).to_owned());
        assert_eq!(ranked, vec![&"Go to Board", &"Go to Backlog"]);
        assert_eq!(
            rank(" boa ", &names, |name| (*name).to_owned()),
            vec![&"Go to Board"]
        );
    }

    #[test]
    fn an_empty_or_blank_text_keeps_every_item() {
        let names = ["a", "b"];
        assert_eq!(rank("   ", &names, |name| (*name).to_owned()).len(), 2);
        assert_eq!(rank("", &names, |name| (*name).to_owned()).len(), 2);
    }

    #[test]
    fn an_accent_a_symbol_and_a_long_text_match_only_what_holds_them() {
        assert_eq!(place("é", "Café"), Some((3, 0)));
        assert_eq!(place("é", "Go to Board"), None);
        assert_eq!(place("…", "Go to Board"), None);
        assert_eq!(place(&"x".repeat(200), "Go to Board"), None);
    }
}
