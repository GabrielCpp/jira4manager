use std::collections::HashMap;

#[derive(Debug)]
pub struct InFlight<T> {
    by_key: HashMap<String, T>,
}

impl<T> Default for InFlight<T> {
    fn default() -> Self {
        Self {
            by_key: HashMap::new(),
        }
    }
}

impl<T> InFlight<T> {
    pub fn begin(&mut self, key: &str, value: T) -> bool {
        if self.by_key.contains_key(key) {
            return false;
        }
        self.by_key.insert(key.to_string(), value);
        true
    }

    pub fn end(&mut self, key: &str) -> Option<T> {
        self.by_key.remove(key)
    }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.by_key.get(key)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.by_key.get_mut(key)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    pub fn clear(&mut self) {
        self.by_key.clear();
    }
}
