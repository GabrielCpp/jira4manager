use adf::{DescriptionView, Held, plain_lines, to_markdown, to_view};
use serde_json::{Value, json};

use super::in_flight::Confirm;
use crate::copy;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SaveKey {
    pub issue: String,
    pub field: String,
}

impl SaveKey {
    #[must_use]
    pub fn new(issue: &str, field: &str) -> Self {
        Self {
            issue: issue.to_owned(),
            field: field.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    pub id: String,
    pub name: String,
    pub doc: Option<Value>,
    pub view: DescriptionView,
    pub markdown: Option<String>,
    pub lock_note: Option<String>,
    pub on_screen: bool,
    pub required: bool,
}

impl Content {
    #[must_use]
    pub fn read(id: &str, name: &str, value: &Value, on_screen: bool, required: bool) -> Self {
        let doc = document_of(value);
        let view = to_view(doc.as_ref());
        let lock_note = match &view {
            DescriptionView::Empty => None,
            DescriptionView::Shown(shown) => copy::lock_note(&shown.held),
        };
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            markdown: to_markdown(doc.as_ref()),
            doc,
            view,
            lock_note,
            on_screen,
            required,
        }
    }

    pub fn replace(&mut self, value: &Value) {
        *self = Self::read(&self.id, &self.name, value, self.on_screen, self.required);
    }

    #[must_use]
    pub fn editable(&self) -> bool {
        self.on_screen && self.markdown.is_some()
    }

    #[must_use]
    pub fn is_empty_paragraph(&self) -> bool {
        holds_nothing(self.doc.as_ref(), &self.view)
    }
}

#[must_use]
pub fn is_empty_paragraph(value: &Value) -> bool {
    let doc = document_of(value);
    holds_nothing(doc.as_ref(), &to_view(doc.as_ref()))
}

fn holds_nothing(doc: Option<&Value>, view: &DescriptionView) -> bool {
    let unsupported_node = matches!(
        view,
        DescriptionView::Shown(shown)
            if shown.held.iter().any(|held| matches!(held, Held::Kind(_)))
    );
    !unsupported_node && doc.is_none_or(|doc| plain_lines(doc).is_empty())
}

fn document_of(value: &Value) -> Option<Value> {
    match value {
        Value::Object(_) => Some(value.clone()),
        Value::String(text) => {
            let paragraphs: Vec<Value> = text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| {
                    json!({"type": "paragraph", "content": [{"type": "text", "text": line}]})
                })
                .collect();
            (!paragraphs.is_empty())
                .then(|| json!({"type": "doc", "version": 1, "content": paragraphs}))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Write,
    Preview,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorMessage {
    Required(String),
    Refused(String),
}

impl EditorMessage {
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Required(text) | Self::Refused(text) => text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    ByButton,
    Reopened,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentEditor {
    pub field: String,
    pub revision: u64,
    pub baseline: String,
    pub opened: Option<Value>,
    pub text: String,
    pub tab: Tab,
    pub preview: Option<DescriptionView>,
    pub message: Option<EditorMessage>,
    pub opened_by: OpenedBy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSave {
    pub name: String,
    pub prior: Option<Value>,
    pub pending: Option<Value>,
    pub markdown: String,
    pub pane_generation: u64,
    pub confirmed_at: Option<i64>,
}

impl Confirm for ContentSave {
    fn confirm(&mut self, at: i64) {
        self.confirmed_at = Some(at);
    }
}

impl ContentSave {
    #[must_use]
    pub fn counts_as_empty(&self) -> bool {
        self.was_empty() && is_empty_doc(self.pending.as_ref())
    }

    #[must_use]
    pub fn was_empty(&self) -> bool {
        is_empty_doc(self.prior.as_ref())
    }
}

fn is_empty_doc(doc: Option<&Value>) -> bool {
    doc.is_none_or(is_empty_paragraph)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedContent {
    pub name: String,
    pub doc: Option<Value>,
    pub over_read: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Save {
    Required,
    Unchanged,
    Clear,
    Send,
}

#[must_use]
pub fn judge_content(text: &str, baseline: &str, required: bool) -> Save {
    let trimmed = text.trim();
    if trimmed.is_empty() && required {
        Save::Required
    } else if trimmed == baseline.trim() {
        Save::Unchanged
    } else if trimmed.is_empty() {
        Save::Clear
    } else {
        Save::Send
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Content, Save, is_empty_paragraph, judge_content};

    fn doc(content: &Value) -> Value {
        json!({"type": "doc", "version": 1, "content": content})
    }

    fn text(words: &str) -> Value {
        doc(&json!([{"type": "paragraph", "content": [{"type": "text", "text": words}]}]))
    }

    #[test]
    fn the_save_checks_run_in_order_on_the_trimmed_text() {
        let long = "a".repeat(20_000);
        let cases = [
            ("", "", true, Save::Required),
            ("  \n\u{a0}\t", "Old", true, Save::Required),
            ("", "", false, Save::Unchanged),
            (" \n ", "Old", false, Save::Clear),
            ("", "---", false, Save::Clear),
            ("Old", "Old", false, Save::Unchanged),
            ("Old", "Old", true, Save::Unchanged),
            ("\n\n  Old \n\n", "Old", false, Save::Unchanged),
            ("One\n\n\nTwo", "One\n\nTwo", false, Save::Send),
            ("New", "", true, Save::Send),
            ("x", "Old", false, Save::Send),
            (long.as_str(), "Old", false, Save::Send),
            ("[ref]: https://example.com", "", false, Save::Send),
        ];
        for (typed, baseline, required, expected) in cases {
            assert_eq!(
                judge_content(typed, baseline, required),
                expected,
                "typed {typed:.40?} over {baseline:?}, required {required}"
            );
        }
    }

    #[test]
    fn a_content_is_editable_when_it_is_on_the_screen_and_markdown_can_write_it() {
        let panel = doc(
            &json!([{"type": "panel", "attrs": {"panelType": "info"}, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Held"}]}]}]),
        );
        let cases = [
            (text("Words"), true, true, Some("Words")),
            (Value::Null, true, true, Some("")),
            (doc(&json!([])), true, true, Some("")),
            (text("Words"), false, false, Some("Words")),
            (panel, true, false, None),
        ];
        for (value, on_screen, editable, markdown) in cases {
            let content = Content::read("description", "Description", &value, on_screen, false);

            assert_eq!(content.editable(), editable, "{value}");
            assert_eq!(content.markdown.as_deref(), markdown, "{value}");
            assert_eq!(content.lock_note.is_some(), markdown.is_none(), "{value}");
        }
    }

    #[test]
    fn a_paragraph_is_empty_when_it_holds_no_text_and_no_unsupported_node() {
        let underlined = doc(&json!([{"type": "paragraph", "content": [
            {"type": "text", "text": " ", "marks": [{"type": "underline"}]}]}]));
        let emoji = doc(&json!([{"type": "paragraph", "content": [
            {"type": "emoji", "attrs": {"shortName": ":smile:"}}]}]));
        let panel = doc(&json!([{"type": "panel", "attrs": {"panelType": "info"}, "content": []}]));
        let empty = [
            Value::Null,
            json!("  \n"),
            doc(&json!([])),
            doc(&json!([{"type": "rule"}])),
            doc(&json!([{"type": "paragraph"}])),
            underlined,
        ];
        let populated = [json!("plain"), text("hi"), emoji, panel];
        for value in empty {
            assert!(is_empty_paragraph(&value), "{value}");
        }
        for value in populated {
            assert!(!is_empty_paragraph(&value), "{value}");
        }
    }
}
