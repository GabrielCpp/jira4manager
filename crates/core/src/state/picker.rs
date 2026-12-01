use jira_api::{ScreenField, Status, Transition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub status: Status,
    pub transition_id: String,
    pub fields: Vec<ScreenField>,
}

impl Offered {
    #[must_use]
    pub fn blocking_names(&self) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|field| field.blocks())
            .map(|field| field.name.as_str())
            .collect()
    }
}

pub fn options(transitions: &[Transition], current_status_id: &str) -> Vec<Offered> {
    let mut offered: Vec<Offered> = Vec::new();
    for transition in transitions {
        if !transition.is_available || transition.to.id == current_status_id {
            continue;
        }
        if offered
            .iter()
            .any(|known| known.status.id == transition.to.id)
        {
            continue;
        }
        offered.push(Offered {
            status: transition.to.clone(),
            transition_id: transition.id.clone(),
            fields: transition.fields.clone(),
        });
    }
    offered
}

#[must_use]
pub fn first_reachable<'a>(offered: &'a [Offered], column: &[String]) -> Option<&'a Offered> {
    column
        .iter()
        .find_map(|status| offered.iter().find(|offered| offered.status.id == *status))
}

#[derive(Debug, Clone)]
pub enum PickerState {
    Loading,
    Ready(Vec<Transition>),
    Failed(String),
}

#[cfg(test)]
mod tests {
    use jira_api::{ScreenField, Transition};

    use super::{first_reachable, options};
    use crate::test_rows::status;

    fn transition(id: &str, to: &str, available: bool) -> Transition {
        Transition {
            id: id.to_owned(),
            name: to.to_owned(),
            to: status(to),
            has_screen: false,
            is_available: available,
            fields: Vec::new(),
        }
    }

    #[test]
    fn the_first_reachable_status_follows_the_column_order_not_the_offer_order() {
        let column = ["Blocked", "In Progress", "Done"].map(str::to_owned);
        for (offers, chosen) in [
            (
                vec![
                    transition("1", "Done", true),
                    transition("2", "In Progress", true),
                    transition("3", "In Progress", true),
                ],
                Some("2"),
            ),
            (
                vec![
                    transition("4", "Blocked", false),
                    transition("5", "Done", true),
                ],
                Some("5"),
            ),
            (vec![transition("6", "To Do", true)], None),
        ] {
            let offered = options(&offers, "Backlog");

            let target = first_reachable(&offered, &column);

            assert_eq!(target.map(|held| held.transition_id.as_str()), chosen);
        }
        assert_eq!(first_reachable(&[], &column), None);
    }

    #[test]
    fn only_a_required_field_without_a_default_blocks_a_transition_in_screen_order() {
        let field = |name: &str, required, has_default_value| ScreenField {
            id: name.to_owned(),
            name: name.to_owned(),
            required,
            has_default_value,
        };
        let mut offered = options(&[transition("1", "Done", true)], "Backlog");
        offered[0].fields = vec![
            field("Fix versions", true, false),
            field("Comment", false, false),
            field("Priority", true, true),
            field("Resolution", true, false),
        ];

        assert_eq!(offered[0].blocking_names(), ["Fix versions", "Resolution"]);
    }
}
