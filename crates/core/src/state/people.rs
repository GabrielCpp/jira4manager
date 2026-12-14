use jira_api::Person;

use crate::state::read_list::ReadList;
use crate::state::value_filters::ValueKey;

pub type People = ReadList<ValueKey>;

#[must_use]
pub fn named(found: &[Person]) -> Vec<ValueKey> {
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
    people
}

#[must_use]
pub fn options(people: &People, ticked: &[ValueKey]) -> Vec<ValueKey> {
    let ReadList::Ready { values, .. } = people else {
        return Vec::new();
    };
    let mut options = vec![ValueKey::None];
    options.extend(values.iter().cloned());
    for key in ticked {
        if !options.iter().any(|known| known.token() == key.token()) {
            options.push(key.clone());
        }
    }
    options.sort_by(ValueKey::order);
    options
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

    fn ready(found: &[Person]) -> People {
        let mut people = People::Unread;
        people.start(1);
        people.arrived(1, named(found));
        people
    }

    fn labels(options: &[ValueKey]) -> Vec<String> {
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
    fn the_options_are_unassigned_then_the_people_by_name_with_case_ignored() {
        let people = ready(&[
            person("c", "carol Diaz"),
            person("a", "Ana Ruiz"),
            person("b", "bob"),
            person("z", ""),
        ]);

        assert_eq!(
            labels(&options(&people, &[])),
            ["none", "Ana Ruiz", "bob", "carol Diaz", "z"]
        );
    }

    #[test]
    fn a_ticked_person_jira_no_longer_lists_stays_an_option() {
        let people = ready(&[person("a", "Ana Ruiz")]);
        let gone = ValueKey::Person {
            account_id: "g".to_owned(),
            name: "Gone Person".to_owned(),
        };

        assert_eq!(
            labels(&options(&people, &[gone])),
            ["none", "Ana Ruiz", "Gone Person"]
        );
    }

    #[test]
    fn nobody_assignable_lists_unassigned_alone() {
        assert_eq!(labels(&options(&ready(&[]), &[])), ["none"]);
    }

    #[test]
    fn a_list_not_ready_has_no_options() {
        assert_eq!(options(&People::Unread, &[]).len(), 0);
        assert_eq!(
            options(
                &People::Loading {
                    generation: 1,
                    outdated: false
                },
                &[]
            )
            .len(),
            0
        );
    }
}
