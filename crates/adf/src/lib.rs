mod markdown;
mod view;

pub use markdown::from_markdown;
pub use view::{Block, DescriptionView, Inline, Marks, Style, to_view};
