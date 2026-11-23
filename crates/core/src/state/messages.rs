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
        });
        let duration = match kind {
            MessageKind::Confirmation => CONFIRMATION_TIME,
            MessageKind::Failure => FAILURE_TIME,
        };
        (self.generation, duration)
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
