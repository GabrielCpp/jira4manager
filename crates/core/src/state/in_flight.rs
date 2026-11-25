use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

use jira_api::JiraError;

pub trait Confirm {
    fn confirm(&mut self, at: i64);
}

#[derive(Debug)]
pub enum Sent<T> {
    Confirmed,
    Refused(T, JiraError),
    Gone,
}

#[derive(Debug)]
pub struct InFlight<T, K = String> {
    by_key: HashMap<K, T>,
}

impl<T, K> Default for InFlight<T, K> {
    fn default() -> Self {
        Self {
            by_key: HashMap::new(),
        }
    }
}

impl<T, K: Eq + Hash> InFlight<T, K> {
    pub fn begin(&mut self, key: impl Into<K>, value: T) -> bool {
        let key = key.into();
        if self.by_key.contains_key(&key) {
            return false;
        }
        self.by_key.insert(key, value);
        true
    }

    pub fn end<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<T>
    where
        K: Borrow<Q>,
    {
        self.by_key.remove(key)
    }

    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&T>
    where
        K: Borrow<Q>,
    {
        self.by_key.get(key)
    }

    pub fn sent<Q: Eq + Hash + ?Sized>(
        &mut self,
        key: &Q,
        result: Result<(), JiraError>,
        now: i64,
    ) -> Sent<T>
    where
        K: Borrow<Q>,
        T: Confirm,
    {
        match result {
            Ok(()) => match self.get_mut(key) {
                Some(save) => {
                    save.confirm(now);
                    Sent::Confirmed
                }
                None => Sent::Gone,
            },
            Err(error) => self
                .end(key)
                .map_or(Sent::Gone, |save| Sent::Refused(save, error)),
        }
    }

    pub fn get_mut<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<&mut T>
    where
        K: Borrow<Q>,
    {
        self.by_key.get_mut(key)
    }

    pub fn contains<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.by_key.contains_key(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &T)> {
        self.by_key.iter()
    }

    pub fn clear(&mut self) {
        self.by_key.clear();
    }
}
