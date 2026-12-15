use gpui::{Div, Stateful, Styled as _};

use crate::theme::DIMMED;
use crate::widget::busy;

#[must_use]
pub fn dimmed(element: Stateful<Div>, on: bool, id: &str) -> Stateful<Div> {
    let element = if on { element.opacity(DIMMED) } else { element };
    busy(element, id, on)
}
