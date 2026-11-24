mod markdown;
mod plain;
mod view;

pub use markdown::from_markdown;
pub use plain::plain_lines;
pub use view::{Block, DescriptionView, Inline, Marks, Style, to_view};
