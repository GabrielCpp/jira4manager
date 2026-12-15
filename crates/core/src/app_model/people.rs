use std::collections::HashMap;

use jira_api::{JiraError, Person};

use super::board_filters::FilterScope;
use super::{AppModel, Cmd};
use crate::copy;
use crate::snapshot::{AssigneePickerView, PeopleView, PickerTick, PillSearch};
use crate::state::filter::contains_needle;
use crate::state::people::{People, named, options as people_options};
use crate::state::read_list::{ReadAnswer, ReadList};
use crate::state::refused_filter::LineSource;
use crate::state::value_filters::{Pill, ValueKey};

fn caption(key: &ValueKey, names: &HashMap<String, usize>) -> String {
    match key {
        ValueKey::Person { account_id, name } => {
            if names.get(name).copied().unwrap_or(0) > 1 {
                copy::same_name_cue(name, account_id)
            } else {
                name.clone()
            }
        }
        _ => copy::UNASSIGNED.to_owned(),
    }
}

fn names_of(options: &[ValueKey]) -> HashMap<String, usize> {
    let mut names: HashMap<String, usize> = HashMap::new();
    for key in options {
        if let ValueKey::Person { name, .. } = key {
            *names.entry(name.clone()).or_default() += 1;
        }
    }
    names
}

impl AppModel {
    pub(super) fn forget_people(&mut self) {
        self.people = People::Unread;
    }

    fn assignee_open(&self) -> bool {
        self.filter_scope()
            .is_some_and(|scope| self.filters_of(scope).values.open == Some(Pill::Assignee))
    }

    pub(super) fn in_scope(&self) -> Option<(FilterScope, String)> {
        let scope = self.filter_scope()?;
        Some((scope, self.scope_project(scope)?))
    }

    fn open_assignee_list(&mut self, scope: FilterScope, project: &str) -> Vec<Cmd> {
        let filters = self.filters_mut(scope);
        filters.types_open = false;
        filters.values.open_list(Pill::Assignee);
        if self.people.needs_read() {
            return self.start_people_read(project);
        }
        Vec::new()
    }

    fn start_people_read(&mut self, project: &str) -> Vec<Cmd> {
        let generation = self.next_generation();
        self.people.start(generation);
        vec![Cmd::ReadPeople {
            epoch: self.epoch,
            project: project.to_owned(),
            generation,
        }]
    }

    pub(super) fn toggle_assignee_list(&mut self) -> Vec<Cmd> {
        let Some((scope, project)) = self.in_scope() else {
            return Vec::new();
        };
        if self.assignee_open() {
            self.filters_mut(scope).values.close_list();
            return Vec::new();
        }
        self.open_assignee_list(scope, &project)
    }

    pub(super) fn close_assignee_list(&mut self) -> Vec<Cmd> {
        if self.assignee_open()
            && let Some(scope) = self.filter_scope()
        {
            self.filters_mut(scope).values.close_list();
        }
        Vec::new()
    }

    pub(super) fn find_person(&mut self, text: &str) -> Vec<Cmd> {
        if self.assignee_open()
            && let Some(scope) = self.filter_scope()
        {
            self.filters_mut(scope).values.set_search(text);
        }
        Vec::new()
    }

    pub(super) fn tick_person(&mut self, id: &str) -> Vec<Cmd> {
        let Some((scope, _)) = self.in_scope() else {
            return Vec::new();
        };
        let ticked = self.filters_of(scope).values.ticked(Pill::Assignee);
        let options = people_options(&self.people, ticked);
        let Some(key) = options.into_iter().find(|key| key.token() == id) else {
            return Vec::new();
        };
        self.filters_mut(scope).values.toggle(Pill::Assignee, key);
        self.start_filter_pause()
    }

    pub(super) fn clear_people(&mut self) -> Vec<Cmd> {
        let Some((scope, _)) = self.in_scope() else {
            return Vec::new();
        };
        if self
            .filters_of(scope)
            .values
            .ticked(Pill::Assignee)
            .is_empty()
        {
            return Vec::new();
        }
        self.filters_mut(scope).values.clear_pill(Pill::Assignee);
        self.send_filter_now()
    }

    pub(super) fn people_read(
        &mut self,
        epoch: u64,
        project: &str,
        generation: u64,
        result: Result<ReadAnswer<Person>, JiraError>,
    ) -> Vec<Cmd> {
        if !self.in_main(epoch) || self.current.as_deref() != Some(project) {
            return Vec::new();
        }
        let refusal = match result {
            Ok(ReadAnswer::Listed(found)) => {
                if self.people.arrived(generation, named(&found)) {
                    self.board_filters.run.refused.clear(LineSource::People);
                    if let Some(memory) = self.memories.get_mut(project) {
                        memory.lists.run.refused.clear(LineSource::People);
                    }
                }
                return Vec::new();
            }
            Ok(ReadAnswer::PastTheLimit) => copy::PEOPLE_PAST_THE_LIMIT.to_owned(),
            Err(error) => copy::people_refusal_line(&error),
        };
        if self.people.failed(generation, refusal.clone()) {
            let scope = self.filter_scope().unwrap_or(FilterScope::Issues);
            if self.assignee_open() {
                self.filters_mut(scope).values.close_list();
            }
            if let Some(run) = self.run_mut(scope) {
                run.refused.raise(LineSource::People, refusal);
            }
        }
        Vec::new()
    }

    pub(super) fn try_people_again(&mut self) -> Vec<Cmd> {
        let Some((scope, project)) = self.in_scope() else {
            return Vec::new();
        };
        if self.people.loading() {
            return Vec::new();
        }
        self.open_assignee_list(scope, &project)
    }

    pub(super) fn refresh_people(&mut self) -> Vec<Cmd> {
        if !self.people.refreshed() {
            return Vec::new();
        }
        let Some(project) = self.current.clone() else {
            return Vec::new();
        };
        self.start_people_read(&project)
    }

    pub(super) fn people_loading(&self) -> bool {
        self.people.loading()
    }

    pub(super) fn assignee_picker(&self, scope: FilterScope, enabled: bool) -> AssigneePickerView {
        let values = &self.filters_of(scope).values;
        let ticked = values.ticked(Pill::Assignee);
        let options = people_options(&self.people, ticked);
        let mut known = options.clone();
        for key in ticked {
            if !known.iter().any(|held| held.token() == key.token()) {
                known.push(key.clone());
            }
        }
        known.sort_by(ValueKey::order);
        let names = names_of(&known);
        let chosen: Vec<&ValueKey> = known
            .iter()
            .filter(|key| ticked.iter().any(|tick| tick.token() == key.token()))
            .collect();
        let shown: Vec<String> = chosen.iter().map(|key| caption(key, &names)).collect();
        let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
        let list = if !enabled || values.open != Some(Pill::Assignee) {
            PeopleView::Closed
        } else if matches!(self.people, ReadList::Ready { .. }) {
            let search = values.search.clone();
            let needle = search.trim().to_lowercase();
            let people = options
                .iter()
                .filter_map(|key| {
                    let name = caption(key, &names);
                    (needle.is_empty() || contains_needle(&name, &needle)).then(|| PickerTick {
                        id: key.token(),
                        ticked: ticked.iter().any(|tick| tick.token() == key.token()),
                        name,
                    })
                })
                .collect();
            PeopleView::Listed {
                search: PillSearch {
                    label: copy::pill_search(Pill::Assignee).to_owned(),
                    text: search,
                    revision: values.search_revision,
                },
                people,
            }
        } else {
            PeopleView::Loading
        };
        AssigneePickerView {
            name: copy::assignee_button(&shown),
            enabled,
            ticked: !ticked.is_empty(),
            list,
        }
    }

    pub(super) fn idle_assignee_picker() -> AssigneePickerView {
        AssigneePickerView {
            name: copy::assignee_button(&[]),
            enabled: false,
            ticked: false,
            list: PeopleView::Closed,
        }
    }
}
