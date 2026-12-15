use crate::state::issue_filter::IssueFilter;
use crate::state::refused_filter::{LineSource, RefusedLine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterState {
    #[default]
    Idle,
    Waiting {
        dimmed: bool,
    },
    Filtering,
}

#[derive(Debug, Clone, Default)]
pub struct FilterRun {
    state: FilterState,
    asked: IssueFilter,
    answered: IssueFilter,
    pub refused: RefusedLine,
}

impl FilterRun {
    #[must_use]
    pub fn state(&self) -> FilterState {
        self.state
    }

    #[must_use]
    pub fn idle(&self) -> bool {
        self.state == FilterState::Idle
    }

    #[must_use]
    pub fn filtering(&self) -> bool {
        self.state == FilterState::Filtering
    }

    #[must_use]
    pub fn dimmed(&self) -> bool {
        matches!(
            self.state,
            FilterState::Waiting { dimmed: true } | FilterState::Filtering
        )
    }

    #[must_use]
    pub fn in_flight(&self) -> bool {
        !self.idle() || self.refused.message().is_some()
    }

    #[must_use]
    pub fn asked(&self) -> &IssueFilter {
        &self.asked
    }

    #[must_use]
    pub fn answered(&self) -> &IssueFilter {
        &self.answered
    }

    #[must_use]
    pub fn holds(&self, filter: &IssueFilter) -> bool {
        self.answered == *filter
            && self.asked == *filter
            && !self.dimmed()
            && self.refused.message().is_none()
    }

    pub fn tick(&mut self) {
        self.state = FilterState::Waiting {
            dimmed: self.dimmed(),
        };
    }

    pub fn filtering_now(&mut self) {
        self.state = FilterState::Filtering;
    }

    pub fn send(&mut self, filter: &IssueFilter) {
        self.state = FilterState::Filtering;
        self.asked.clone_from(filter);
    }

    pub fn refresh(&mut self, filter: &IssueFilter) {
        if self.in_flight() {
            self.state = FilterState::Filtering;
        }
        self.asked.clone_from(filter);
    }

    pub fn settle(&mut self, filter: &IssueFilter) {
        self.answered.clone_from(filter);
        self.asked.clone_from(filter);
    }

    pub fn answer(&mut self) {
        self.answered.clone_from(&self.asked);
    }

    pub fn landed(&mut self) {
        self.answer();
        self.state = FilterState::Idle;
        self.refused.clear(LineSource::Filters);
    }

    pub fn stop(&mut self) {
        self.state = FilterState::Idle;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn refuse(&mut self, message: String) {
        self.state = FilterState::Idle;
        self.asked.clone_from(&self.answered);
        self.refused.raise(LineSource::Filters, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticked(id: &str) -> IssueFilter {
        IssueFilter {
            types: vec![id.to_owned()],
            ..IssueFilter::default()
        }
    }

    #[test]
    fn a_tick_waits_and_keeps_the_dimming_it_had() {
        let mut run = FilterRun::default();
        run.tick();
        assert_eq!(run.state(), FilterState::Waiting { dimmed: false });
        run.send(&ticked("1"));
        run.tick();
        assert_eq!(run.state(), FilterState::Waiting { dimmed: true });
        assert!(run.dimmed());
    }

    #[test]
    fn a_send_asks_the_filter_and_a_landing_answers_it_and_clears_the_line() {
        let mut run = FilterRun::default();
        run.refused.raise(LineSource::Filters, "no".to_owned());
        run.send(&ticked("1"));
        assert!(run.filtering());
        assert!(run.answered().is_empty());
        run.landed();
        assert!(run.idle());
        assert_eq!(run.answered(), &ticked("1"));
        assert_eq!(run.refused.message(), None);
    }

    #[test]
    fn a_refresh_filters_only_when_a_filter_is_in_flight_or_a_line_shows() {
        let mut run = FilterRun::default();
        run.refresh(&ticked("1"));
        assert!(run.idle());
        run.refused.raise(LineSource::Filters, "no".to_owned());
        run.refresh(&ticked("2"));
        assert!(run.filtering());
    }

    #[test]
    fn a_refusal_goes_idle_with_the_line() {
        let mut run = FilterRun::default();
        run.send(&ticked("1"));
        run.refuse("no".to_owned());
        assert!(run.idle());
        assert_eq!(run.refused.message(), Some("no"));
    }

    #[test]
    fn settling_answers_and_asks_the_same_filter_without_a_state_change() {
        let mut run = FilterRun::default();
        run.tick();
        run.settle(&ticked("3"));
        assert_eq!(run.answered(), &ticked("3"));
        assert_eq!(run.state(), FilterState::Waiting { dimmed: false });
    }
}
