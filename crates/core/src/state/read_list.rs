#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadAnswer<T> {
    Listed(Vec<T>),
    PastTheLimit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadList<T> {
    Unread,
    Loading { generation: u64, outdated: bool },
    Ready { values: Vec<T>, stale: bool },
    Failed { reason: String },
}

impl<T> ReadList<T> {
    #[must_use]
    pub fn needs_read(&self) -> bool {
        match self {
            Self::Unread | Self::Failed { .. } => true,
            Self::Ready { stale, .. } => *stale,
            Self::Loading { .. } => false,
        }
    }

    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed { reason } => Some(reason),
            _ => None,
        }
    }

    pub fn start(&mut self, generation: u64) {
        *self = Self::Loading {
            generation,
            outdated: false,
        };
    }

    pub fn refreshed(&mut self) -> bool {
        match self {
            Self::Loading { .. } => true,
            Self::Ready { stale, .. } => {
                *stale = true;
                false
            }
            Self::Failed { .. } => {
                *self = Self::Unread;
                false
            }
            Self::Unread => false,
        }
    }

    pub fn outdate(&mut self) {
        match self {
            Self::Loading { outdated, .. } => *outdated = true,
            Self::Ready { stale, .. } => *stale = true,
            Self::Unread | Self::Failed { .. } => {}
        }
    }

    fn awaits(&self, generation: u64) -> bool {
        matches!(self, Self::Loading { generation: held, .. } if *held == generation)
    }

    pub fn arrived(&mut self, generation: u64, values: Vec<T>) -> bool {
        if !self.awaits(generation) {
            return false;
        }
        let stale = matches!(self, Self::Loading { outdated: true, .. });
        *self = Self::Ready { values, stale };
        true
    }

    pub fn failed(&mut self, generation: u64, reason: String) -> bool {
        if !self.awaits(generation) {
            return false;
        }
        *self = Self::Failed { reason };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_when_unread_failed_or_stale_and_not_while_loading() {
        let mut list: ReadList<u8> = ReadList::Unread;
        assert!(list.needs_read());
        list.start(3);
        assert!(!list.needs_read());
        assert!(list.arrived(3, Vec::new()));
        assert!(!list.needs_read());
        list.refreshed();
        assert!(list.needs_read());
        let mut failed: ReadList<u8> = ReadList::Failed {
            reason: "x".to_owned(),
        };
        assert!(failed.needs_read());
        assert!(!failed.refreshed());
        assert_eq!(failed, ReadList::Unread);
    }

    #[test]
    fn only_the_generation_that_is_loading_may_answer() {
        let mut list: ReadList<u8> = ReadList::Unread;
        list.start(4);
        assert!(!list.arrived(3, vec![1]));
        assert!(!list.failed(5, "late".to_owned()));
        assert_eq!(
            list,
            ReadList::Loading {
                generation: 4,
                outdated: false
            }
        );
        assert!(list.failed(4, "reason".to_owned()));
        assert_eq!(list.failure(), Some("reason"));
        assert!(!list.arrived(4, Vec::new()));
    }

    #[test]
    fn a_refresh_during_a_read_asks_for_a_new_one() {
        let mut list: ReadList<u8> = ReadList::Loading {
            generation: 1,
            outdated: false,
        };
        assert!(list.refreshed());
    }

    #[test]
    fn a_failed_list_keeps_no_values() {
        let mut list: ReadList<u8> = ReadList::Unread;
        list.start(1);
        list.arrived(1, vec![1]);
        list.start(2);
        list.failed(2, "no".to_owned());
        assert_eq!(
            list,
            ReadList::Failed {
                reason: "no".to_owned()
            }
        );
    }

    #[test]
    fn a_stale_list_keeps_its_values_until_the_next_read() {
        let mut list: ReadList<u8> = ReadList::Unread;
        list.start(1);
        list.arrived(1, vec![7, 8]);
        list.refreshed();
        assert_eq!(
            list,
            ReadList::Ready {
                values: vec![7, 8],
                stale: true
            }
        );
    }

    #[test]
    fn an_outdated_list_is_read_again_on_the_next_open() {
        let mut ready: ReadList<u8> = ReadList::Unread;
        ready.start(1);
        ready.arrived(1, vec![7]);
        ready.outdate();
        assert!(ready.needs_read());
        assert_eq!(
            ready,
            ReadList::Ready {
                values: vec![7],
                stale: true
            }
        );
        let mut unread: ReadList<u8> = ReadList::Unread;
        unread.outdate();
        assert_eq!(unread, ReadList::Unread);
    }

    #[test]
    fn a_read_that_began_before_the_change_lands_as_stale() {
        let mut list: ReadList<u8> = ReadList::Unread;
        list.start(1);
        list.outdate();
        assert!(list.loading());
        assert!(list.arrived(1, vec![1]));
        assert_eq!(
            list,
            ReadList::Ready {
                values: vec![1],
                stale: true
            }
        );
        assert!(list.needs_read());
    }
}
