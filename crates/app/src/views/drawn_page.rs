use j4m_core::snapshot::{BoardPage, MainView};

#[derive(Default, PartialEq, Eq)]
pub struct DrawnPage(Option<(String, Option<u64>)>);

impl DrawnPage {
    pub fn turned_to<C>(&self, page: Option<&BoardPage<C>>) -> Option<Self> {
        self.turned(page.map(BoardPage::drawn))
    }

    pub fn turned_to_board(&self, main: Option<&MainView>) -> Option<Self> {
        self.turned(main.and_then(|main| {
            main.board
                .as_ref()
                .map(BoardPage::drawn)
                .or_else(|| main.backlog.as_ref().map(BoardPage::drawn))
        }))
    }

    fn turned(&self, drawn: Option<(&str, Option<u64>)>) -> Option<Self> {
        let drawn = Self(drawn.map(|(project, board)| (project.to_owned(), board)));
        (drawn != *self).then_some(drawn)
    }
}
