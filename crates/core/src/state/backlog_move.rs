use std::collections::HashMap;

use jira_api::{IssueRow, MOVE_LIMIT};

use crate::snapshot::SectionKey;
use crate::state::backlog::Destination;

#[derive(Debug, Clone)]
pub struct BacklogMove {
    pub project: String,
    pub board: Option<u64>,
    pub from: SectionKey,
    pub to: Destination,
    pub row: Option<IssueRow>,
    pub started: u64,
}

#[derive(Debug, Clone)]
pub struct MoveRun {
    pub project: String,
    pub board: Option<u64>,
    pub to: Destination,
    pub keys: Vec<String>,
    pub sent: usize,
    pub field: Option<String>,
    pub sources: Vec<SectionKey>,
    pub former: HashMap<SectionKey, Vec<String>>,
    pub former_name: String,
    pub picked: bool,
    pub era: u64,
}

impl MoveRun {
    pub fn next_batch(&mut self) -> Option<Vec<String>> {
        let rest = self.keys.get(self.sent..).filter(|rest| !rest.is_empty())?;
        let batch = rest[..rest.len().min(MOVE_LIMIT)].to_vec();
        self.sent += batch.len();
        Some(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(count: usize) -> MoveRun {
        MoveRun {
            project: "CASE".to_owned(),
            board: Some(1),
            to: Destination {
                to: SectionKey::Backlog,
                name: "Backlog".to_owned(),
                active: false,
                detail: String::new(),
            },
            keys: (1..=count).map(|at| format!("A-{at}")).collect(),
            sent: 0,
            field: None,
            sources: Vec::new(),
            former: HashMap::new(),
            former_name: String::new(),
            picked: false,
            era: 0,
        }
    }

    #[test]
    fn a_run_goes_in_batches_of_at_most_fifty_in_order_and_then_none() {
        for (count, sizes) in [
            (1, vec![1]),
            (49, vec![49]),
            (50, vec![50]),
            (51, vec![50, 1]),
            (100, vec![50, 50]),
            (101, vec![50, 50, 1]),
            (120, vec![50, 50, 20]),
        ] {
            let mut held = run(count);

            let batches: Vec<Vec<String>> = std::iter::from_fn(|| held.next_batch()).collect();

            let cut: Vec<usize> = batches.iter().map(Vec::len).collect();
            assert_eq!(cut, sizes, "{count}");
            assert_eq!(batches.concat(), held.keys, "{count}");
            assert_eq!(held.next_batch(), None, "{count}");
        }
    }
}
