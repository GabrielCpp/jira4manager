use std::collections::{HashMap, HashSet};

use jira_api::IssueRow;

use crate::state::groups::GroupKind;
use crate::state::issue_list::IssueList;

#[derive(Debug, Clone, Default)]
pub struct SeenRows {
    rows: IssueList,
    kinds: HashMap<String, GroupKind>,
}

impl SeenRows {
    pub fn read<'a>(&mut self, kind: GroupKind, rows: impl IntoIterator<Item = &'a IssueRow>) {
        let rows: Vec<&IssueRow> = rows.into_iter().collect();
        let keys: HashSet<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        self.rows.retain(|row| !keys.contains(row.key.as_str()));
        for row in rows {
            self.kinds.insert(row.key.clone(), kind);
            self.rows.keep(row.clone());
        }
    }

    pub fn forget(&mut self, gone: impl Fn(GroupKind) -> bool) {
        self.kinds.retain(|_, &mut kind| !gone(kind));
        self.rows.retain(|row| self.kinds.contains_key(&row.key));
    }

    pub fn moved(&mut self, key: &str, to: GroupKind) {
        if let Some(kind) = self.kinds.get_mut(key) {
            *kind = to;
        }
    }

    pub fn oldest_first(&self) -> impl Iterator<Item = (GroupKind, &IssueRow)> {
        self.rows
            .rows()
            .iter()
            .filter_map(|row| Some((*self.kinds.get(&row.key)?, row)))
    }

    pub fn list_mut(&mut self) -> &mut IssueList {
        &mut self.rows
    }
}
