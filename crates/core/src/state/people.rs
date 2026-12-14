use jira_api::Person;

use crate::state::value_filters::ValueKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeopleAnswer {
    Listed(Vec<Person>),
    PastTheLimit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum People {
    #[default]
    Unread,
    Loading {
        generation: u64,
    },
    Ready {
        people: Vec<ValueKey>,
        stale: bool,
    },
    Failed,
}

impl People {
    #[must_use]
    pub fn needs_read(&self) -> bool {
        match self {
            Self::Unread | Self::Failed => true,
            Self::Ready { stale, .. } => *stale,
            Self::Loading { .. } => false,
        }
    }

    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    pub fn start(&mut self, generation: u64) {
        *self = Self::Loading { generation };
    }

    pub fn refreshed(&mut self) -> bool {
        match self {
            Self::Loading { .. } => true,
            Self::Ready { stale, .. } => {
                *stale = true;
                false
            }
            Self::Failed => {
                *self = Self::Unread;
                false
            }
            Self::Unread => false,
        }
    }

    pub fn arrived(&mut self, generation: u64, found: &[Person]) -> bool {
        if *self != (Self::Loading { generation }) {
            return false;
        }
        let mut people: Vec<ValueKey> = found
            .iter()
            .map(|person| ValueKey::Person {
                account_id: person.account_id.clone(),
                name: if person.display_name.trim().is_empty() {
                    person.account_id.clone()
                } else {
                    person.display_name.clone()
                },
            })
            .collect();
        people.sort_by(ValueKey::order);
        *self = Self::Ready {
            people,
            stale: false,
        };
        true
    }

    pub fn failed(&mut self, generation: u64) -> bool {
        if *self != (Self::Loading { generation }) {
            return false;
        }
        *self = Self::Failed;
        true
    }

    #[must_use]
    pub fn options(&self, ticked: &[ValueKey]) -> Vec<ValueKey> {
        let Self::Ready { people, .. } = self else {
            return Vec::new();
        };
        let mut options = vec![ValueKey::None];
        options.extend(people.iter().cloned());
        for key in ticked {
            if !options.iter().any(|known| known.token() == key.token()) {
                options.push(key.clone());
            }
        }
        options.sort_by(ValueKey::order);
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, name: &str) -> Person {
        Person {
            account_id: id.to_owned(),
            display_name: name.to_owned(),
            email_address: None,
        }
    }

    fn named(options: &[ValueKey]) -> Vec<String> {
        options
            .iter()
            .map(|key| match key {
                ValueKey::None => "none".to_owned(),
                ValueKey::Person { name, .. } => name.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_list_is_read_when_unread_failed_or_stale_and_not_while_loading() {
        let mut people = People::Unread;
        assert!(people.needs_read());
        people.start(3);
        assert!(!people.needs_read());
        assert!(people.arrived(3, &[]));
        assert!(!people.needs_read());
        people.refreshed();
        assert!(people.needs_read());
        let mut failed = People::Failed;
        assert!(failed.needs_read());
        assert!(!failed.refreshed());
        assert_eq!(failed, People::Unread);
    }

    #[test]
    fn only_the_generation_that_is_loading_may_answer() {
        let mut people = People::Unread;
        people.start(4);
        assert!(!people.arrived(3, &[person("a", "A")]));
        assert!(!people.failed(5));
        assert_eq!(people, People::Loading { generation: 4 });
        assert!(people.failed(4));
        assert_eq!(people, People::Failed);
        assert!(!people.arrived(4, &[]));
    }

    #[test]
    fn a_refresh_during_a_read_asks_for_a_new_one() {
        let mut people = People::Loading { generation: 1 };
        assert!(people.refreshed());
    }

    #[test]
    fn the_options_are_unassigned_then_the_people_by_name_with_case_ignored() {
        let mut people = People::Unread;
        people.start(1);
        people.arrived(
            1,
            &[
                person("c", "carol Diaz"),
                person("a", "Ana Ruiz"),
                person("b", "bob"),
                person("z", ""),
            ],
        );

        assert_eq!(
            named(&people.options(&[])),
            ["none", "Ana Ruiz", "bob", "carol Diaz", "z"]
        );
    }

    #[test]
    fn a_ticked_person_jira_no_longer_lists_stays_an_option() {
        let mut people = People::Unread;
        people.start(1);
        people.arrived(1, &[person("a", "Ana Ruiz")]);
        let gone = ValueKey::Person {
            account_id: "g".to_owned(),
            name: "Gone Person".to_owned(),
        };

        assert_eq!(
            named(&people.options(&[gone])),
            ["none", "Ana Ruiz", "Gone Person"]
        );
    }

    #[test]
    fn nobody_assignable_lists_unassigned_alone() {
        let mut people = People::Unread;
        people.start(1);
        people.arrived(1, &[]);

        assert_eq!(named(&people.options(&[])), ["none"]);
    }

    #[test]
    fn a_list_not_ready_has_no_options() {
        assert_eq!(People::Unread.options(&[]).len(), 0);
        assert_eq!(People::Loading { generation: 1 }.options(&[]).len(), 0);
    }
}
