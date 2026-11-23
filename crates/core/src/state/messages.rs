use std::time::Duration;

use crate::copy::{CONFIRMATION_TIME, FAILURE_TIME};
use crate::snapshot::{MessageKind, MessageView};

#[derive(Debug, Default)]
pub struct Messages {
    current: Option<MessageView>,
    generation: u64,
}

impl Messages {
    pub fn show(&mut self, text: impl Into<String>, kind: MessageKind) -> (u64, Duration) {
        self.generation += 1;
        self.current = Some(MessageView {
            text: text.into(),
            kind,
            browse: None,
        });
        let duration = match kind {
            MessageKind::Confirmation => CONFIRMATION_TIME,
            MessageKind::Failure => FAILURE_TIME,
        };
        (self.generation, duration)
    }

    pub fn show_browse(&mut self, text: impl Into<String>, key: &str) -> (u64, Duration) {
        let shown = self.show(text, MessageKind::Failure);
        if let Some(message) = self.current.as_mut() {
            message.browse = Some(key.to_owned());
        }
        shown
    }

    pub fn expire(&mut self, generation: u64) {
        if generation == self.generation {
            self.current = None;
        }
    }

    pub fn clear(&mut self) {
        self.generation += 1;
        self.current = None;
    }

    pub fn view(&self) -> Option<MessageView> {
        self.current.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::Messages;
    use crate::copy::FAILURE_TIME;
    use crate::snapshot::MessageKind;

    #[test]
    fn show_browse_holds_a_failure_with_the_issue_key_for_the_failure_time() {
        let mut messages = Messages::default();
        let (generation, duration) = messages.show_browse("blocked", "CASE-3");
        let shown = messages.view().unwrap();
        assert_eq!(shown.text, "blocked");
        assert_eq!(shown.kind, MessageKind::Failure);
        assert_eq!(shown.browse.as_deref(), Some("CASE-3"));
        assert_eq!(duration, FAILURE_TIME);
        assert_eq!(generation, 1);
    }

    #[test]
    fn a_newer_message_replaces_the_key_and_the_old_generation_no_longer_expires_it() {
        let mut messages = Messages::default();
        let (old, _) = messages.show_browse("blocked", "CASE-3");
        let (new, _) = messages.show("refused", MessageKind::Failure);
        assert_eq!(messages.view().unwrap().browse, None);
        messages.expire(old);
        assert!(messages.view().is_some());
        messages.expire(new);
        assert!(messages.view().is_none());
    }
}
