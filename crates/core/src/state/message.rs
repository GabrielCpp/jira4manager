use std::collections::VecDeque;
use std::time::Duration;

use crate::copy::{
    ATTACH_TOAST_TIME, CONFIRMATION_TIME, CREATE_TOAST_TIME, FAILURE_TIME, FINISH_IN_BROWSER,
    MOVE_FAILURE_TIME, OPEN_IN_BROWSER, REMOVED_TOAST_TIME, SAVE_FAILURE_TIME,
};
use crate::snapshot::{MessageKind, MessageView, Opens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastClass {
    Confirmation,
    Notice,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    view: MessageView,
    class: ToastClass,
    duration: Duration,
    finishes: bool,
    about: Option<(String, u64)>,
    replaces: bool,
    move_failure: bool,
}

impl Toast {
    #[must_use]
    pub fn plain(text: impl Into<String>, kind: MessageKind) -> Self {
        let (class, duration) = match kind {
            MessageKind::Confirmation => (ToastClass::Notice, CONFIRMATION_TIME),
            MessageKind::Failure => (ToastClass::Failure, FAILURE_TIME),
        };
        Self {
            view: MessageView {
                text: text.into(),
                kind,
                browse: None,
                browse_label: String::new(),
                dismiss: false,
                open: None,
            },
            class,
            duration,
            finishes: false,
            about: None,
            replaces: false,
            move_failure: false,
        }
    }

    #[must_use]
    pub fn browse(text: impl Into<String>, key: &str) -> Self {
        let mut toast = Self::plain(text, MessageKind::Failure);
        toast.view.browse = Some(key.to_owned());
        OPEN_IN_BROWSER.clone_into(&mut toast.view.browse_label);
        toast.view.dismiss = true;
        toast
    }

    #[must_use]
    pub fn finish(text: impl Into<String>, key: &str) -> Self {
        let mut toast = Self::browse(text, key);
        FINISH_IN_BROWSER.clone_into(&mut toast.view.browse_label);
        toast.duration = SAVE_FAILURE_TIME;
        toast.finishes = true;
        toast
    }

    #[must_use]
    pub fn about(mut self, key: &str, at: u64) -> Self {
        self.about = Some((key.to_owned(), at));
        self
    }

    #[must_use]
    pub fn created(text: impl Into<String>, key: &str) -> Self {
        Self::opening(text, Opens::Issue(key.to_owned()))
    }

    #[must_use]
    pub fn created_child(text: impl Into<String>, opens: Opens) -> Self {
        Self::opening(text, opens)
    }

    #[must_use]
    pub fn created_epic(text: impl Into<String>, project: &str, key: &str) -> Self {
        Self::opening(
            text,
            Opens::Epic {
                project: project.to_owned(),
                key: key.to_owned(),
            },
        )
    }

    fn opening(text: impl Into<String>, opens: Opens) -> Self {
        let mut toast = Self::plain(text, MessageKind::Confirmation);
        toast.view.open = Some(opens);
        toast.duration = CREATE_TOAST_TIME;
        toast
    }

    #[must_use]
    pub fn dismissable(text: impl Into<String>, duration: Duration) -> Self {
        let mut toast = Self::plain(text, MessageKind::Failure);
        toast.view.dismiss = true;
        toast.duration = duration;
        toast
    }

    #[must_use]
    pub fn board(text: impl Into<String>) -> Self {
        let mut toast = Self::dismissable(text, FAILURE_TIME);
        toast.replaces = true;
        toast
    }

    #[must_use]
    pub fn board_confirmed(text: impl Into<String>) -> Self {
        let mut toast = Self::moved(text);
        toast.duration = FAILURE_TIME;
        toast.replaces = true;
        toast
    }

    #[must_use]
    pub fn board_browse(text: impl Into<String>, key: &str) -> Self {
        let mut toast = Self::browse(text, key);
        toast.replaces = true;
        toast
    }

    #[must_use]
    pub fn added(text: impl Into<String>) -> Self {
        Self::noticed(text, MessageKind::Confirmation)
    }

    #[must_use]
    pub fn unconfirmed(text: impl Into<String>) -> Self {
        Self::noticed(text, MessageKind::Failure)
    }

    fn noticed(text: impl Into<String>, kind: MessageKind) -> Self {
        let mut toast = Self::dismissable(text, ATTACH_TOAST_TIME);
        toast.view.kind = kind;
        toast.class = ToastClass::Notice;
        toast
    }

    #[must_use]
    pub fn moved(text: impl Into<String>) -> Self {
        let mut toast = Self::plain(text, MessageKind::Confirmation);
        toast.view.dismiss = true;
        toast.class = ToastClass::Confirmation;
        toast
    }

    #[must_use]
    pub fn removed(text: impl Into<String>) -> Self {
        let mut toast = Self::moved(text);
        toast.duration = REMOVED_TOAST_TIME;
        toast
    }

    #[must_use]
    pub fn move_failed(text: impl Into<String>) -> Self {
        let mut toast = Self::dismissable(text, MOVE_FAILURE_TIME);
        toast.move_failure = true;
        toast
    }
}

pub type Timer = (u64, Duration);

#[derive(Debug, Default)]
pub struct Messages {
    current: Option<Toast>,
    waiting: VecDeque<Toast>,
    generation: u64,
}

impl Messages {
    pub fn post(&mut self, toast: Toast) -> Option<Timer> {
        let waits = self.current.as_ref().is_some_and(|current| {
            let replaced =
                toast.replaces || current.replaces && toast.view.kind == MessageKind::Failure;
            current.class == ToastClass::Failure && !replaced
        });
        if !waits {
            return Some(self.display(toast));
        }
        if toast.class != ToastClass::Confirmation {
            self.waiting.push_back(toast);
        }
        None
    }

    fn display(&mut self, toast: Toast) -> Timer {
        self.generation += 1;
        let duration = toast.duration;
        self.current = Some(toast);
        (self.generation, duration)
    }

    fn advance(&mut self) -> Option<Timer> {
        self.current = None;
        self.waiting.pop_front().map(|toast| self.display(toast))
    }

    pub fn expire(&mut self, generation: u64) -> Option<Timer> {
        if generation != self.generation {
            return None;
        }
        self.dismiss()
    }

    pub fn dismiss(&mut self) -> Option<Timer> {
        self.current.as_ref()?;
        self.advance()
    }

    pub fn clear_move_failures(&mut self) -> Option<Timer> {
        self.drop_where(|toast| toast.move_failure)
    }

    pub fn dismiss_finish(&mut self, key: &str) -> Option<Timer> {
        self.drop_where(|toast| toast.finishes && toast.view.browse.as_deref() == Some(key))
    }

    pub fn dismiss_finish_except(&mut self, key: &str) -> Option<Timer> {
        self.drop_where(|toast| {
            toast.finishes && toast.about.is_none() && toast.view.browse.as_deref() != Some(key)
        })
    }

    pub fn dismiss_about(&mut self, key: &str, before: u64) -> Option<Timer> {
        self.drop_where(|toast| {
            toast
                .about
                .as_ref()
                .is_some_and(|(about, at)| about == key && *at < before)
        })
    }

    fn drop_where(&mut self, dropped: impl Fn(&Toast) -> bool) -> Option<Timer> {
        self.waiting.retain(|toast| !dropped(toast));
        if self.current.as_ref().is_some_and(dropped) {
            self.advance()
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.generation += 1;
        self.current = None;
        self.waiting.clear();
    }

    pub fn view(&self) -> Option<MessageView> {
        self.current.as_ref().map(|toast| toast.view.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Messages, Toast};
    use crate::copy::FAILURE_TIME;
    use crate::snapshot::{MessageKind, Opens};

    fn failure(text: &str) -> Toast {
        Toast::dismissable(text, Duration::from_secs(4))
    }

    fn shown(messages: &Messages) -> Option<String> {
        messages.view().map(|view| view.text)
    }

    #[test]
    fn a_browse_toast_holds_a_failure_with_the_issue_key_for_the_failure_time() {
        let mut messages = Messages::default();
        let (generation, duration) = messages.post(Toast::browse("blocked", "CASE-3")).unwrap();
        let view = messages.view().unwrap();
        assert_eq!(view.text, "blocked");
        assert_eq!(view.kind, MessageKind::Failure);
        assert_eq!(view.browse.as_deref(), Some("CASE-3"));
        assert!(view.dismiss);
        assert_eq!(duration, FAILURE_TIME);
        assert_eq!(generation, 1);
    }

    #[test]
    fn a_created_toast_offers_open_and_no_dismiss_and_lasts_four_seconds() {
        let mut messages = Messages::default();
        let (generation, duration) = messages
            .post(Toast::created("Created CASE-12.", "CASE-12"))
            .unwrap();
        let view = messages.view().unwrap();
        assert_eq!(view.open, Some(Opens::Issue("CASE-12".to_owned())));
        assert!(!view.dismiss);
        assert_eq!(duration, Duration::from_secs(4));
        let (second, _) = messages
            .post(Toast::created("Created CASE-13.", "CASE-13"))
            .unwrap();
        assert_eq!(messages.expire(generation), None);
        assert_eq!(
            messages.view().unwrap().open,
            Some(Opens::Issue("CASE-13".to_owned()))
        );
        assert_eq!(messages.expire(second), None);
        assert!(messages.view().is_none());
    }

    #[test]
    fn a_plain_message_has_no_dismiss_and_a_move_confirmation_has_one_for_the_confirmation_time() {
        let mut messages = Messages::default();
        messages.post(Toast::plain("saved", MessageKind::Confirmation));
        assert!(!messages.view().unwrap().dismiss);
        let (_, duration) = messages
            .post(Toast::moved("CASE-1 moved to Sprint 15"))
            .unwrap();
        let view = messages.view().unwrap();
        assert!(view.dismiss);
        assert_eq!(view.kind, MessageKind::Confirmation);
        assert_eq!(duration, Duration::from_millis(2_600));
        let (_, duration) = messages.post(Toast::removed("CASE-1 removed")).unwrap();
        assert!(messages.view().unwrap().dismiss);
        assert_eq!(duration, Duration::from_secs(4));
    }

    #[test]
    fn a_new_move_drops_the_shown_and_waiting_move_failures_and_keeps_the_rest() {
        let mut messages = Messages::default();
        let (first, _) = messages
            .post(Toast::move_failed("A-1 did not move"))
            .unwrap();
        messages.post(failure("pane refused"));
        messages.post(Toast::move_failed("A-2 did not move"));
        assert!(messages.view().unwrap().dismiss);

        let (second, _) = messages.clear_move_failures().unwrap();

        assert_ne!(first, second);
        assert_eq!(shown(&messages).as_deref(), Some("pane refused"));
        assert_eq!(messages.clear_move_failures(), None);
        assert_eq!(messages.expire(second), None);
        assert_eq!(shown(&messages), None);
    }

    #[test]
    fn a_confirmation_or_a_notice_is_replaced_at_once() {
        for first in [
            Toast::moved("moved"),
            Toast::plain("signed in", MessageKind::Confirmation),
        ] {
            for second in [
                Toast::moved("moved again"),
                Toast::created("created", "CASE-2"),
                failure("refused"),
            ] {
                let mut messages = Messages::default();
                let (old, _) = messages.post(first.clone()).unwrap();
                let (new, _) = messages.post(second.clone()).unwrap();
                assert_ne!(old, new);
                assert_eq!(shown(&messages), Some(second.view.text.clone()));
                assert_eq!(messages.expire(old), None);
                assert!(messages.view().is_some());
                assert_eq!(messages.expire(new), None);
                assert!(messages.view().is_none());
            }
        }
    }

    #[test]
    fn an_added_notice_waits_under_a_refusal_and_replaces_an_unconfirmed_one() {
        let mut messages = Messages::default();
        let (first, _) = messages.post(failure("refused")).unwrap();

        assert_eq!(messages.post(Toast::added("added")), None);

        assert_eq!(shown(&messages).as_deref(), Some("refused"));
        let (_, time) = messages.expire(first).unwrap();
        let view = messages.view().unwrap();
        assert_eq!(
            (view.text.as_str(), view.kind, view.dismiss, time),
            (
                "added",
                MessageKind::Confirmation,
                true,
                Duration::from_secs(4)
            )
        );

        messages.post(Toast::unconfirmed("unconfirmed"));
        let view = messages.view().unwrap();
        assert_eq!((view.kind, view.dismiss), (MessageKind::Failure, true));
        let (_, time) = messages.post(Toast::added("added later")).unwrap();
        assert_eq!(shown(&messages).as_deref(), Some("added later"));
        assert_eq!(time, Duration::from_secs(4));
    }

    #[test]
    fn a_confirmation_under_a_failure_is_dropped_for_good() {
        let mut messages = Messages::default();
        let (first, _) = messages.post(failure("refused")).unwrap();

        assert_eq!(messages.post(Toast::moved("moved")), None);

        assert_eq!(shown(&messages).as_deref(), Some("refused"));
        assert_eq!(messages.expire(first), None);
        assert_eq!(shown(&messages), None);
    }

    #[test]
    fn failures_and_notices_under_a_failure_wait_their_turn_for_their_full_time() {
        let mut messages = Messages::default();
        let (first, _) = messages.post(failure("one")).unwrap();
        assert_eq!(messages.post(failure("two")), None);
        assert_eq!(messages.post(Toast::created("created", "CASE-2")), None);
        assert_eq!(messages.post(Toast::browse("three", "CASE-3")), None);
        assert_eq!(shown(&messages).as_deref(), Some("one"));

        let (second, time) = messages.expire(first).unwrap();
        assert_eq!(
            (shown(&messages).as_deref(), time),
            (Some("two"), Duration::from_secs(4))
        );
        let (third, _) = messages.dismiss().unwrap();
        assert_ne!(second, third);
        assert_eq!(shown(&messages).as_deref(), Some("created"));
        let (fourth, time) = messages.post(failure("late")).unwrap();
        assert_eq!(time, Duration::from_secs(4));
        assert_eq!(shown(&messages).as_deref(), Some("late"));
        let (fifth, time) = messages.expire(fourth).unwrap();
        assert_eq!(
            (shown(&messages).as_deref(), time),
            (Some("three"), FAILURE_TIME)
        );
        assert_eq!(messages.expire(fifth), None);
        assert_eq!(shown(&messages), None);
    }

    #[test]
    fn a_finish_toast_offers_finish_in_the_browser_for_four_seconds() {
        let mut messages = Messages::default();

        let (_, duration) = messages.post(Toast::finish("blocked", "CASE-3")).unwrap();

        let view = messages.view().unwrap();
        assert_eq!(view.browse.as_deref(), Some("CASE-3"));
        assert_eq!(view.browse_label, "Finish in the browser");
        assert!(view.dismiss);
        assert_eq!(view.kind, MessageKind::Failure);
        assert_eq!(duration, Duration::from_secs(4));
    }

    #[test]
    fn a_finish_toast_goes_when_its_issue_opens_the_browser_or_another_epic_opens() {
        for (leaves, drops) in [
            ((true, "CASE-3"), true),
            ((true, "CASE-4"), false),
            ((false, "CASE-3"), false),
            ((false, "CASE-4"), true),
        ] {
            let (opened_browser, key) = leaves;
            let mut messages = Messages::default();
            messages.post(Toast::finish("blocked", "CASE-3"));
            messages.post(failure("next"));

            if opened_browser {
                messages.dismiss_finish(key);
            } else {
                messages.dismiss_finish_except(key);
            }

            let expected = if drops { "next" } else { "blocked" };
            assert_eq!(shown(&messages).as_deref(), Some(expected), "{leaves:?}");
        }
        let mut messages = Messages::default();
        messages.post(Toast::browse("an issue's", "CASE-3"));
        messages.dismiss_finish_except("CASE-9");
        assert_eq!(shown(&messages).as_deref(), Some("an issue's"));
    }

    #[test]
    fn a_success_drops_the_older_shown_and_waiting_toasts_about_that_issue_alone() {
        let mut messages = Messages::default();
        let (first, _) = messages.post(failure("a one").about("CASE-3", 1)).unwrap();
        messages.post(failure("b").about("CASE-4", 2));
        messages.post(failure("a two").about("CASE-3", 3));
        messages.post(failure("a late").about("CASE-3", 9));
        messages.post(Toast::finish("a stop", "CASE-3"));

        let (second, _) = messages.dismiss_about("CASE-3", 5).unwrap();

        assert_ne!(first, second);
        assert_eq!(shown(&messages).as_deref(), Some("b"));
        assert_eq!(messages.expire(first), None);
        messages.expire(second);
        assert_eq!(shown(&messages).as_deref(), Some("a late"));
        assert_eq!(messages.dismiss_about("CASE-3", 5), None);
        assert_eq!(shown(&messages).as_deref(), Some("a late"));
        messages.dismiss();
        assert_eq!(shown(&messages).as_deref(), Some("a stop"));
    }

    #[test]
    fn a_cleared_slot_drops_the_waiting_toasts_and_ignores_old_timers() {
        let mut messages = Messages::default();
        let (first, _) = messages.post(failure("one")).unwrap();
        messages.post(failure("two"));

        messages.clear();

        assert_eq!(shown(&messages), None);
        assert_eq!(messages.expire(first), None);
        assert_eq!(messages.dismiss(), None);
        assert!(messages.post(Toast::moved("moved")).is_some());
    }

    #[test]
    fn a_board_toast_replaces_the_one_showing_and_any_later_failure_replaces_it() {
        let mut messages = Messages::default();
        messages.post(failure("pane refused"));
        let (first, time) = messages.post(Toast::board("first")).unwrap();
        assert_eq!(
            (shown(&messages).as_deref(), time),
            (Some("first"), FAILURE_TIME)
        );

        let (second, time) = messages.post(Toast::board_browse("second", "A-2")).unwrap();
        assert_eq!(time, FAILURE_TIME);
        assert_eq!(messages.view().unwrap().browse.as_deref(), Some("A-2"));
        assert_eq!(messages.expire(first), None);
        assert_eq!(shown(&messages).as_deref(), Some("second"));

        assert_eq!(messages.post(Toast::moved("moved")), None);
        assert_eq!(messages.post(Toast::added("added")), None);
        let (third, _) = messages.post(failure("later failure")).unwrap();
        assert_ne!(second, third);
        assert_eq!(shown(&messages).as_deref(), Some("later failure"));
        assert_eq!(messages.post(failure("waits")), None);
        messages.expire(third);
        assert_eq!(shown(&messages).as_deref(), Some("added"));
    }

    #[test]
    fn a_board_toast_stays_when_its_issue_opens_the_browser() {
        let mut messages = Messages::default();
        messages.post(Toast::board_browse("needs fields", "A-2"));

        messages.dismiss_finish("A-2");
        messages.dismiss_finish_except("A-3");

        assert_eq!(shown(&messages).as_deref(), Some("needs fields"));
        assert_eq!(messages.dismiss(), None);
        assert_eq!(shown(&messages), None);
    }
}
