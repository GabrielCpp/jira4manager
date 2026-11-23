use std::collections::HashMap;

use jira_api::{ScreenField, Status};

#[derive(Debug, Clone)]
pub struct Change {
    pub chosen: Status,
    pub fields: Vec<ScreenField>,
}

#[derive(Debug, Default)]
pub struct Changes {
    in_flight: HashMap<String, Change>,
}

impl Changes {
    pub fn begin(&mut self, key: &str, change: Change) -> bool {
        if self.in_flight.contains_key(key) {
            return false;
        }
        self.in_flight.insert(key.to_string(), change);
        true
    }

    pub fn end(&mut self, key: &str) -> Option<Change> {
        self.in_flight.remove(key)
    }

    pub fn get(&self, key: &str) -> Option<&Change> {
        self.in_flight.get(key)
    }

    pub fn clear(&mut self) {
        self.in_flight.clear();
    }
}
