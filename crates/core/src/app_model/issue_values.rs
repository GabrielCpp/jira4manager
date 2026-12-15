use jira_api::JiraError;

use super::board_filters::FilterScope;
use super::{AppModel, Cmd};
use crate::copy;
use crate::state::issue_values::{IssueValues, OfferedValue};
use crate::state::read_list::ReadAnswer;
use crate::state::value_filters::{Pill, ValueKey};

impl AppModel {
    pub(super) fn forget_values(&mut self) {
        self.values = IssueValues::default();
    }

    pub(super) fn start_values_read(&mut self, project: &str, pill: Pill) -> Vec<Cmd> {
        let generation = self.next_generation();
        let epic_types = self
            .memories
            .get(project)
            .and_then(|memory| memory.epic_types.clone());
        let project_id = self.project_id(project).unwrap_or_default();
        let Some(list) = self.values.list_mut(pill) else {
            return Vec::new();
        };
        list.start(generation);
        vec![Cmd::ReadValues {
            epoch: self.epoch,
            project: project.to_owned(),
            project_id,
            pill,
            epic_types,
            generation,
        }]
    }

    pub(super) fn values_read(
        &mut self,
        epoch: u64,
        project: &str,
        pill: Pill,
        generation: u64,
        result: Result<ReadAnswer<OfferedValue>, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) || self.current.as_deref() != Some(project) {
            return Vec::new();
        }
        let Some(list) = self.values.list_mut(pill) else {
            return Vec::new();
        };
        match result {
            Ok(ReadAnswer::Listed(values)) => list.arrived(generation, values),
            Ok(ReadAnswer::PastTheLimit) => {
                list.failed(generation, copy::VALUES_PAST_THE_LIMIT.to_owned())
            }
            Err(error) => list.failed(generation, copy::value_reason(&error)),
        };
        self.settle_pill();
        Vec::new()
    }

    pub(super) fn try_pill_again(&mut self, pill: Pill) -> Vec<Cmd> {
        let Some((_, project)) = self.in_scope() else {
            return Vec::new();
        };
        let failed = self
            .values
            .list(pill)
            .is_some_and(|list| list.failure().is_some());
        if !failed {
            return Vec::new();
        }
        self.start_values_read(&project, pill)
    }

    pub(super) fn epics_outdated(&mut self) {
        if let Some(list) = self.values.list_mut(Pill::Epic) {
            list.outdate();
        }
    }

    pub(super) fn epic_added_to(&mut self, project: &str) {
        if self.current.as_deref() == Some(project) {
            self.epics_outdated();
        }
    }

    pub(super) fn epic_changed(&mut self, key: &str, summary: Option<&str>) {
        let ticked = [FilterScope::Issues, FilterScope::Board]
            .into_iter()
            .any(|scope| {
                self.filters_of(scope)
                    .values
                    .ticked(Pill::Epic)
                    .iter()
                    .any(|value| matches!(value, ValueKey::Epic { key: own, .. } if own == key))
            });
        if !self.values.may_hold_epic(key) && !ticked {
            return;
        }
        self.epics_outdated();
        if let Some(summary) = summary {
            for scope in [FilterScope::Issues, FilterScope::Board] {
                self.filters_mut(scope).values.retitle_epic(key, summary);
            }
        }
    }

    pub(super) fn refresh_values(&mut self) -> Vec<Cmd> {
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        let mut again: Vec<Pill> = self
            .values
            .lists_mut()
            .filter_map(|(pill, list)| list.refreshed().then_some(pill))
            .collect();
        let open = [FilterScope::Issues, FilterScope::Board]
            .into_iter()
            .find_map(|scope| self.filters_of(scope).values.open);
        if let Some(open) = open
            && !again.contains(&open)
            && self
                .values
                .list(open)
                .is_some_and(|list| matches!(list, crate::state::read_list::ReadList::Unread))
        {
            again.push(open);
        }
        again
            .into_iter()
            .flat_map(|pill| self.start_values_read(&project, pill))
            .collect()
    }
}
