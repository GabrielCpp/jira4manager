use std::collections::HashSet;

use crate::state::backlog::DrawnKey;

#[derive(Debug, Default)]
pub struct Selection {
    scope: Option<(String, u64)>,
    keys: HashSet<String>,
    anchor: Option<String>,
    era: u64,
}

impl Selection {
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.keys.is_empty() && self.anchor.is_none()
    }

    #[must_use]
    pub fn era(&self) -> u64 {
        self.era
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.keys.remove(key) {
            self.keys.insert(key.to_owned());
        }
        self.anchor = Some(key.to_owned());
    }

    pub fn range_to(&mut self, order: &[DrawnKey<'_>], key: &str) {
        let at = |wanted: &str| order.iter().position(|held| held.key == wanted);
        let Some(to) = at(key) else {
            return;
        };
        let from = self.anchor.as_deref().and_then(at).unwrap_or(to);
        let taken = order[from.min(to)..=from.max(to)]
            .iter()
            .filter(|held| held.drawn && held.selectable)
            .map(|held| held.key.to_owned());
        self.keys.extend(taken);
        self.anchor = Some(key.to_owned());
    }

    pub fn add<'a>(&mut self, keys: impl IntoIterator<Item = &'a String>) {
        self.keys.extend(keys.into_iter().cloned());
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.anchor = None;
    }

    pub fn drop_anchor(&mut self) {
        self.anchor = None;
    }

    pub fn rescope(&mut self, project: &str, board: Option<u64>) {
        let held = self.scope.as_ref().is_some_and(|(scoped, at)| {
            scoped == project && board.is_none_or(|board| board == *at)
        });
        if held {
            return;
        }
        if self.scope.is_some() {
            self.clear();
            self.era += 1;
        }
        self.scope = board.map(|board| (project.to_owned(), board));
    }

    pub fn retain(&mut self, eligible: impl Fn(&str) -> bool) {
        self.keys.retain(|key| eligible(key));
        if self.anchor.as_deref().is_some_and(|key| !eligible(key)) {
            self.anchor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::SectionKey;

    fn order(held: &[(&'static str, bool, bool)]) -> Vec<DrawnKey<'static>> {
        held.iter()
            .map(|&(key, drawn, selectable)| DrawnKey {
                key,
                section: SectionKey::Backlog,
                drawn,
                selectable,
            })
            .collect()
    }

    fn rows() -> Vec<DrawnKey<'static>> {
        order(&[
            ("A-1", true, true),
            ("A-2", true, false),
            ("A-3", false, true),
            ("A-4", true, true),
            ("A-5", true, true),
        ])
    }

    fn sorted(selection: &Selection) -> Vec<&str> {
        let mut keys: Vec<&str> = selection.keys.iter().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn a_toggle_adds_then_removes_and_moves_the_anchor() {
        let mut held = Selection::default();

        held.toggle("A-1");
        held.toggle("A-4");
        held.toggle("A-1");

        assert_eq!(sorted(&held), ["A-4"]);
        assert_eq!(held.anchor.as_deref(), Some("A-1"));
    }

    #[test]
    fn a_range_runs_both_ways_over_drawn_selectable_rows_and_only_adds() {
        for (anchor, to) in [("A-1", "A-5"), ("A-5", "A-1")] {
            let mut held = Selection::default();
            held.toggle("A-9");
            held.toggle(anchor);

            held.range_to(&rows(), to);

            assert_eq!(sorted(&held), ["A-1", "A-4", "A-5", "A-9"], "{anchor}");
            assert_eq!(held.anchor.as_deref(), Some(to));
        }
    }

    #[test]
    fn a_range_with_no_anchor_takes_the_clicked_row_alone_and_keeps_the_rest() {
        let mut held = Selection::default();
        held.add([&"A-9".to_owned()]);

        held.range_to(&rows(), "A-4");

        assert_eq!(sorted(&held), ["A-4", "A-9"]);
        assert_eq!(held.anchor.as_deref(), Some("A-4"));
    }

    #[test]
    fn an_anchor_in_a_collapsed_section_runs_from_its_place_without_taking_it() {
        let mut held = Selection {
            anchor: Some("A-3".to_owned()),
            ..Selection::default()
        };

        held.range_to(&rows(), "A-5");

        assert_eq!(sorted(&held), ["A-4", "A-5"]);
    }

    #[test]
    fn a_new_project_or_board_empties_the_selection_and_starts_an_era() {
        let mut held = Selection::default();
        held.rescope("CASE", Some(1));
        held.toggle("A-1");

        held.rescope("CASE", Some(1));
        held.rescope("CASE", None);
        assert_eq!((held.count(), held.era()), (1, 0));

        held.rescope("CASE", Some(2));
        assert_eq!((held.count(), held.era()), (0, 1));
        assert!(held.is_idle());

        held.toggle("A-1");
        held.rescope("OPS", None);
        assert_eq!((held.count(), held.era()), (0, 2));

        held.rescope("CASE", Some(2));
        assert_eq!(held.era(), 2);
    }

    #[test]
    fn retain_drops_the_ineligible_keys_and_an_ineligible_anchor_even_when_unselected() {
        let mut held = Selection::default();
        held.toggle("A-1");
        held.toggle("A-4");
        held.toggle("A-5");
        held.toggle("A-5");

        held.retain(|key| key != "A-4" && key != "A-5");

        assert_eq!(sorted(&held), ["A-1"]);
        assert_eq!(held.anchor, None);
    }
}
