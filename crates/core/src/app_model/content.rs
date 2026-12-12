use adf::{DescriptionView, from_markdown_over, to_view};
use jira_api::{IssueContent, IssueEdit, JiraError, format_jira_time};
use serde_json::Value;

use super::navigate::LineShown;
use super::{AppModel, Cmd};
use crate::copy::{self, Messages, OtherFields};
use crate::snapshot::{ContentControl, ContentView, EditorView};
use crate::state::content_edit::{
    Content, ContentEditor, ContentSave, EditorMessage, EndedContent, OpenedBy, Save, SaveKey, Tab,
    judge_content,
};
use crate::state::detail_pane::{DESCRIPTION_ID, Pane, ReadState};
use crate::state::in_flight::{InFlight, Sent};
use crate::state::issue_list::RowPatch;
use crate::state::properties::Entry;

pub(super) fn counted<'a>(
    saves: &'a InFlight<ContentSave, SaveKey>,
    key: &'a str,
    empty_while_saving: fn(&ContentSave) -> bool,
) -> impl Fn(&Entry) -> bool + 'a {
    move |entry| match saves.get(&SaveKey::new(key, &entry.id)) {
        Some(save) => empty_while_saving(save),
        None => entry.is_empty(),
    }
}

fn loaded_content<'a>(pane: &'a Pane, field: &str) -> Option<&'a Content> {
    match &pane.read {
        ReadState::Done(loaded) => loaded.content(field),
        ReadState::Loading | ReadState::Failed(_) => None,
    }
}

fn editable<'a>(pane: &'a Pane, field: &str) -> Option<&'a Content> {
    loaded_content(pane, field).filter(|content| content.editable())
}

fn editor_of<'a>(pane: &'a mut Pane, field: &str) -> Option<&'a mut ContentEditor> {
    pane.editor.as_mut().filter(|editor| editor.field == field)
}

fn shows_as_empty(field: &str, content: &Content) -> bool {
    if field == DESCRIPTION_ID {
        content.view == DescriptionView::Empty
    } else {
        content.is_empty_paragraph()
    }
}

fn block_prefix(field: &str) -> String {
    if field == DESCRIPTION_ID {
        field.to_owned()
    } else {
        format!("paragraph-{field}")
    }
}

fn block(pane: &Pane, content: &Content, control: ContentControl) -> ContentView {
    let description = content.id == DESCRIPTION_ID;
    let drawn_empty = !description && content.lock_note.is_none() && content.is_empty_paragraph();
    let saving = matches!(control, ContentControl::Saving { .. });
    ContentView {
        prefix: block_prefix(&content.id),
        field: content.id.clone(),
        name: content.name.clone(),
        view: if drawn_empty && !saving {
            DescriptionView::Empty
        } else {
            content.view.clone()
        },
        empty_text: if description {
            copy::NO_DESCRIPTION
        } else {
            copy::EMPTY_PARAGRAPH
        }
        .to_owned(),
        lock_note: content.lock_note.clone().filter(|_| !saving),
        lock_label: if description {
            copy::OPEN_IN_BROWSER.to_owned()
        } else {
            copy::open_field_in_browser(&content.name)
        },
        control,
        reread: pane
            .reread_content
            .contains(&content.id)
            .then(|| copy::REREAD.to_owned()),
    }
}

impl AppModel {
    pub(super) fn start_content_edit(&mut self, key: &str, field: &str) {
        if self.content_saves.contains(&SaveKey::new(key, field)) {
            return;
        }
        let revision = self.editor_revision + 1;
        let Some(pane) = self.pane_on(key) else {
            return;
        };
        if pane.editor.is_some() {
            return;
        }
        let Some(content) = editable(pane, field) else {
            return;
        };
        let editor = opened_over(content, revision, OpenedBy::ByButton);
        pane.retitle.edit = None;
        pane.control = None;
        pane.editor = Some(editor);
        self.editor_revision = revision;
    }

    pub(super) fn set_content_text(&mut self, key: &str, field: &str) {
        if let Some(editor) = self.pane_on(key).and_then(|pane| editor_of(pane, field)) {
            editor.message = None;
        }
    }

    pub(super) fn choose_content_tab(&mut self, key: &str, field: &str, tab: Tab, text: String) {
        let Some(editor) = self.pane_on(key).and_then(|pane| editor_of(pane, field)) else {
            return;
        };
        editor.preview = (tab == Tab::Preview && !text.trim().is_empty())
            .then(|| to_view(from_markdown_over(&text, editor.opened.as_ref()).as_ref()));
        editor.tab = tab;
        editor.text = text;
    }

    pub(super) fn cancel_content_edit(&mut self, key: &str, field: &str) {
        if let Some(pane) = self.pane_on(key)
            && editor_of(pane, field).is_some()
        {
            pane.editor = None;
        }
    }

    pub(super) fn submit_content(&mut self, key: &str, field: &str, text: String) -> Vec<Cmd> {
        let Some(pane) = self.pane_on(key) else {
            return Vec::new();
        };
        let Some(content) = loaded_content(pane, field) else {
            return Vec::new();
        };
        let (name, required, prior) = (content.name.clone(), content.required, content.doc.clone());
        let Some(editor) = editor_of(pane, field) else {
            return Vec::new();
        };
        editor.message = None;
        let pending = match judge_content(&text, &editor.baseline, required) {
            Save::Required => {
                editor.message = Some(EditorMessage::Required(copy::content_required(&name)));
                editor.text = text;
                return Vec::new();
            }
            Save::Unchanged => {
                pane.editor = None;
                return Vec::new();
            }
            Save::Clear => None,
            Save::Send => from_markdown_over(&text, editor.opened.as_ref()),
        };
        let pane_generation = pane.generation;
        pane.editor = None;
        pane.reread_content.remove(field);
        let edit = IssueEdit::content(field, pending.clone());
        self.restart_save(key, field);
        self.content_saves.begin(
            SaveKey::new(key, field),
            ContentSave {
                name,
                prior,
                pending,
                markdown: text,
                pane_generation,
                confirmed_at: None,
            },
        );
        vec![Cmd::SaveContent {
            epoch: self.epoch,
            key: key.to_owned(),
            field: field.to_owned(),
            edit,
        }]
    }

    pub(super) fn content_sent(
        &mut self,
        epoch: u64,
        key: &str,
        field: &str,
        result: Result<(), JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let at = SaveKey::new(key, field);
        let (save, error) = match self.content_saves.sent(&at, result, self.now) {
            Sent::Confirmed => {
                return vec![Cmd::ReadContent {
                    epoch,
                    key: key.to_owned(),
                    field: field.to_owned(),
                }];
            }
            Sent::Refused(save, error) => (save, error),
            Sent::Gone => return Vec::new(),
        };
        self.refused_save(
            key,
            field,
            &save.name,
            &error,
            Messages::First,
            LineShown::WhereLeft,
        );
        self.settle_left(key);
        let Some(reason) = copy::failure_reason(field, &error, OtherFields::Ignored) else {
            return Vec::new();
        };
        self.restore_content(key, field, &save, &reason);
        self.save_failed(key, copy::content_not_saved(key, &save.name, &reason))
    }

    fn restore_content(&mut self, key: &str, field: &str, save: &ContentSave, reason: &str) {
        let revision = self.editor_revision + 1;
        let Some(pane) = self.pane_on(key) else {
            return;
        };
        let ReadState::Done(loaded) = &mut pane.read else {
            let ended = EndedContent {
                name: save.name.clone(),
                doc: save.prior.clone(),
                over_read: false,
            };
            pane.ended_content.insert(field.to_owned(), ended);
            return;
        };
        if !loaded.content(field).is_some_and(Content::editable) {
            return;
        }
        loaded.set_content(field, save.prior.as_ref());
        if pane.generation != save.pane_generation
            || pane.editor.is_some()
            || pane.retitle.edit.is_some()
            || pane.control.is_some()
        {
            return;
        }
        let Some(content) = editable(pane, field) else {
            return;
        };
        let mut editor = opened_over(content, revision, OpenedBy::Reopened);
        editor.text.clone_from(&save.markdown);
        editor.message = Some(EditorMessage::Refused(reason.to_owned()));
        pane.editor = Some(editor);
        self.editor_revision = revision;
    }

    pub(super) fn content_read(
        &mut self,
        epoch: u64,
        key: &str,
        field: &str,
        result: Result<IssueContent, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) {
            return Vec::new();
        }
        let line_shown = self.counts_an_empty_field(ContentSave::counts_as_empty);
        let Some(save) = self.content_saves.end(&SaveKey::new(key, field)) else {
            return Vec::new();
        };
        let confirmed = result.is_ok();
        let doc = match result {
            Ok(mut read) => read.fields.remove(field).filter(|doc| *doc != Value::Null),
            Err(_) => save.pending,
        };
        let updated = save.confirmed_at.unwrap_or(self.now);
        let patch = RowPatch {
            updated: Some(format_jira_time(updated)),
            ..RowPatch::default()
        };
        self.keep(key, patch);
        if let Some(pane) = self.pane_on(key) {
            match &mut pane.read {
                ReadState::Done(loaded) => loaded.set_content(field, doc.as_ref()),
                ReadState::Loading | ReadState::Failed(_) => {
                    let ended = EndedContent {
                        name: save.name,
                        doc,
                        over_read: true,
                    };
                    pane.ended_content.insert(field.to_owned(), ended);
                }
            }
            if !confirmed {
                pane.reread_content.insert(field.to_owned());
            }
        }
        let stays_revealed = if self.counts_an_empty_field(ContentSave::counts_as_empty) {
            line_shown
        } else {
            self.counts_an_empty_field(ContentSave::was_empty)
        };
        if let Some(pane) = self.pane_on(key) {
            pane.reveal &= stays_revealed;
        }
        self.settle_left(key);
        let mut cmds = self.write_confirmed(key, field, updated);
        cmds.extend(self.reread_epics_after(key, field));
        cmds
    }

    pub(super) fn content_view(&self, pane: &Pane, content: &Content) -> ContentView {
        let save = self
            .content_saves
            .get(&SaveKey::new(&pane.key, &content.id));
        if let Some(save) = save {
            let mut pending = content.clone();
            pending.replace(save.pending.as_ref().unwrap_or(&Value::Null));
            let add = shows_as_empty(&content.id, &pending);
            return block(pane, &pending, ContentControl::Saving { add });
        }
        let editor = pane.editor.as_ref().filter(|open| open.field == content.id);
        let control = match editor {
            Some(open) => ContentControl::Open(EditorView {
                revision: open.revision,
                text: open.text.clone(),
                tab: open.tab,
                preview: open.preview.clone(),
                message: open
                    .message
                    .as_ref()
                    .map(|message| message.text().to_owned()),
                opened_by: open.opened_by,
            }),
            None if !content.editable() => ContentControl::None,
            None if shows_as_empty(&content.id, content) => ContentControl::Add,
            None => ContentControl::Edit,
        };
        block(pane, content, control)
    }

    pub(super) fn held_content(&self, pane: &Pane) -> Vec<ContentView> {
        if matches!(pane.read, ReadState::Done(_)) {
            return Vec::new();
        }
        let mut fields: Vec<&str> = self
            .content_saves
            .iter()
            .filter(|(at, _)| at.issue == pane.key)
            .map(|(at, _)| at.field.as_str())
            .chain(pane.ended_content.keys().map(String::as_str))
            .collect();
        fields.sort_unstable_by_key(|field| (*field != DESCRIPTION_ID, *field));
        fields.dedup();
        fields
            .into_iter()
            .filter_map(|field| {
                let save = self.content_saves.get(&SaveKey::new(&pane.key, field));
                let (name, doc) = match save {
                    Some(save) => (&save.name, &save.pending),
                    None => pane
                        .ended_content
                        .get(field)
                        .map(|ended| (&ended.name, &ended.doc))?,
                };
                let doc = doc.as_ref();
                let content = Content::read(field, name, doc.unwrap_or(&Value::Null), false, false);
                let control = match save {
                    Some(_) => ContentControl::Saving {
                        add: shows_as_empty(field, &content),
                    },
                    None => ContentControl::None,
                };
                Some(block(pane, &content, control))
            })
            .collect()
    }

    pub(super) fn paragraph_views(&self, pane: &Pane, paragraphs: &[Content]) -> Vec<ContentView> {
        paragraphs
            .iter()
            .filter(|content| {
                pane.is_epic()
                    || pane.reveal
                    || !content.is_empty_paragraph()
                    || pane
                        .editor
                        .as_ref()
                        .is_some_and(|open| open.field == content.id)
                    || self
                        .content_saves
                        .contains(&SaveKey::new(&pane.key, &content.id))
            })
            .map(|content| self.content_view(pane, content))
            .collect()
    }
}

fn opened_over(content: &Content, revision: u64, opened_by: OpenedBy) -> ContentEditor {
    let markdown = content.markdown.clone().unwrap_or_default();
    ContentEditor {
        field: content.id.clone(),
        revision,
        baseline: markdown.clone(),
        opened: content.doc.clone(),
        text: markdown,
        tab: Tab::Write,
        preview: None,
        message: None,
        opened_by,
    }
}
