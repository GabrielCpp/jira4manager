use j4m_core::snapshot::BoardPage;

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
}
