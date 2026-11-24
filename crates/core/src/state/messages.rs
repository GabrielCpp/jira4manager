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
            dismiss: false,
            open: None,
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
            message.dismiss = true;
        }
        shown
    }

    pub fn show_created(&mut self, text: impl Into<String>, key: &str) -> (u64, Duration) {
        let (generation, _) = self.show(text, MessageKind::Confirmation);
        if let Some(message) = self.current.as_mut() {
            message.open = Some(key.to_owned());
        }
        (generation, crate::copy::CREATE_TOAST_TIME)
    }

    pub fn show_dismissable(
        &mut self,
        text: impl Into<String>,
        duration: Duration,
    ) -> (u64, Duration) {
        let (generation, _) = self.show(text, MessageKind::Failure);
        if let Some(message) = self.current.as_mut() {
            message.dismiss = true;
        }
        (generation, duration)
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
    use std::time::Duration;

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
        assert!(shown.dismiss);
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

    #[test]
    fn a_created_toast_offers_open_and_no_dismiss_and_lasts_four_seconds() {
        let mut messages = Messages::default();
        let (generation, duration) = messages.show_created("Created CASE-12.", "CASE-12");
        let shown = messages.view().unwrap();
        assert_eq!(shown.open.as_deref(), Some("CASE-12"));
        assert!(!shown.dismiss);
        assert_eq!(duration, Duration::from_secs(4));
        let (second, _) = messages.show_created("Created CASE-13.", "CASE-13");
        messages.expire(generation);
        assert_eq!(messages.view().unwrap().open.as_deref(), Some("CASE-13"));
        messages.expire(second);
        assert!(messages.view().is_none());
    }

    #[test]
    fn a_plain_message_has_no_dismiss_and_a_dismissable_one_has_no_browse() {
        let mut messages = Messages::default();
        messages.show("saved", MessageKind::Confirmation);
        assert!(!messages.view().unwrap().dismiss);
        messages.show_dismissable("no browser", Duration::from_secs(4));
        let shown = messages.view().unwrap();
        assert!(shown.dismiss);
        assert_eq!(shown.browse, None);
        assert_eq!(shown.kind, MessageKind::Failure);
    }

    #[test]
    fn a_second_dismissable_message_restarts_the_clock_and_the_first_timer_no_longer_expires_it() {
        let mut messages = Messages::default();
        let (first, duration) = messages.show_dismissable("one", Duration::from_secs(4));
        assert_eq!(duration, Duration::from_secs(4));
        let (second, _) = messages.show_dismissable("two", Duration::from_secs(4));
        assert_ne!(first, second);
        messages.expire(first);
        assert_eq!(messages.view().unwrap().text, "two");
        messages.expire(second);
        assert!(messages.view().is_none());
    }
}
