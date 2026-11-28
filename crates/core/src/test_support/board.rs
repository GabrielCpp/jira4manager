use crate::snapshot::{BoardContent, BoardView, MainView, Screen, Snapshot};

fn board_main(snapshot: &Snapshot) -> Option<&MainView> {
    match &snapshot.screen {
        Screen::Main(main) => Some(main),
        Screen::Checking | Screen::SignIn(_) => None,
    }
}

#[must_use]
pub fn board_of(snapshot: &Snapshot) -> Option<&BoardView> {
    board_main(snapshot)?.board.as_ref()
}

#[must_use]
pub fn board_line_of(snapshot: &Snapshot) -> Option<String> {
    board_main(snapshot)?.header.as_ref()?.board_line.clone()
}

#[must_use]
pub fn board_columns(content: &BoardContent) -> Vec<(String, Vec<String>)> {
    let BoardContent::Columns { columns, .. } = content else {
        return Vec::new();
    };
    columns
        .iter()
        .map(|column| {
            let keys = column.cards.iter().map(|card| card.key.clone()).collect();
            (column.name.clone(), keys)
        })
        .collect()
}

#[must_use]
pub fn named_columns(columns: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    columns
        .iter()
        .map(|(name, keys)| {
            let keys = keys.iter().map(|key| (*key).to_owned()).collect();
            ((*name).to_owned(), keys)
        })
        .collect()
}
