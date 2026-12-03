use j4m_core::snapshot::{BoardPage, MainView};

#[derive(Default, PartialEq, Eq)]
pub struct DrawnPage(Option<(String, Option<u64>)>);

impl DrawnPage {
    pub fn turned_to<C>(&self, page: Option<&BoardPage<C>>) -> Option<Self> {
        let drawn = Self(
            page.map(BoardPage::drawn)
                .map(|(project, board)| (project.to_owned(), board)),
        );
        (drawn != *self).then_some(drawn)
    }

    pub fn turned_to_board(&self, main: Option<&MainView>) -> Option<Self> {
        let drawn = main.and_then(|main| {
            main.board
                .as_ref()
                .map(BoardPage::drawn)
                .or_else(|| main.backlog.as_ref().map(BoardPage::drawn))
        });
        let drawn = Self(drawn.map(|(project, board)| (project.to_owned(), board)));
        (drawn != *self).then_some(drawn)
    }
}
