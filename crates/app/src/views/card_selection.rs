use crate::views::body_walk::Spot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
}

#[must_use]
pub fn select(columns: &[usize], from: Option<Spot>, step: Step) -> Option<Spot> {
    let Some((column, card)) = from else {
        return columns
            .iter()
            .position(|cards| *cards > 0)
            .map(|column| (column, 0));
    };
    let beside = |at: &usize| columns.get(*at).is_some_and(|cards| *cards > 0);
    let landed = |at: usize| Some((at, card.min(columns.get(at)?.checked_sub(1)?)));
    match step {
        Step::Up => card.checked_sub(1).map(|card| (column, card)),
        Step::Down => columns
            .get(column)
            .filter(|cards| card + 1 < **cards)
            .map(|_| (column, card + 1)),
        Step::Left => (0..column).rev().find(beside).and_then(landed),
        Step::Right => (column + 1..columns.len()).find(beside).and_then(landed),
    }
}

#[must_use]
pub fn adjacent(columns: usize, from: usize, left: bool) -> Option<usize> {
    if left {
        from.checked_sub(1)
    } else {
        Some(from + 1).filter(|next| *next < columns)
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, adjacent, select};

    #[test]
    fn the_selection_stops_at_the_edges_skips_empty_columns_and_clamps_the_row() {
        let columns = [3, 0, 1];
        for (from, step, landed) in [
            (Some((0, 2)), Step::Right, Some((2, 0))),
            (Some((2, 0)), Step::Left, Some((0, 0))),
            (Some((0, 0)), Step::Up, None),
            (Some((0, 0)), Step::Down, Some((0, 1))),
            (Some((0, 2)), Step::Down, None),
            (Some((0, 1)), Step::Up, Some((0, 0))),
            (Some((0, 0)), Step::Left, None),
            (Some((2, 0)), Step::Right, None),
            (None, Step::Up, Some((0, 0))),
            (None, Step::Down, Some((0, 0))),
            (None, Step::Left, Some((0, 0))),
            (None, Step::Right, Some((0, 0))),
        ] {
            assert_eq!(select(&columns, from, step), landed, "{from:?} {step:?}");
        }
        assert_eq!(select(&[0, 2], None, Step::Down), Some((1, 0)));
        assert_eq!(select(&[0, 0], None, Step::Down), None);
        assert_eq!(select(&[1, 4], Some((1, 3)), Step::Left), Some((0, 0)));
        assert_eq!(select(&[3, 3], Some((0, 2)), Step::Right), Some((1, 2)));
        assert_eq!(select(&[3, 3], Some((1, 1)), Step::Left), Some((0, 1)));
        assert_eq!(select(&[3, 2], Some((0, 2)), Step::Right), Some((1, 1)));
    }

    #[test]
    fn the_adjacent_column_ends_at_the_first_and_the_last() {
        for (from, left, next) in [
            (0, true, None),
            (0, false, Some(1)),
            (2, true, Some(1)),
            (2, false, None),
        ] {
            assert_eq!(adjacent(3, from, left), next, "{from} {left}");
        }
    }
}
