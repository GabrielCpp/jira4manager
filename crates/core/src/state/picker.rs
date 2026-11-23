use jira_api::{Status, Transition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub status: Status,
    pub transition_id: String,
}

pub fn options(transitions: &[Transition], current_status_id: &str) -> Vec<Offered> {
    let mut offered: Vec<Offered> = Vec::new();
    for transition in transitions {
        if transition.has_screen
            || !transition.is_available
            || transition.to.id == current_status_id
        {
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
        });
    }
    offered
}

#[derive(Debug, Clone)]
pub enum PickerState {
    Loading,
    Ready(Vec<Transition>),
    Failed(String),
}
