use jira_api::Token;

use crate::credential_store::{CredentialStore, KeychainError};

const SERVICE: &str = "jira4manager";
const USER: &str = "api-token";

#[derive(Debug, Clone, Copy, Default)]
pub struct KeyringStore;

impl KeyringStore {
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    fn entry() -> Result<keyring::Entry, keyring::Error> {
        keyring::Entry::new(SERVICE, USER)
    }
}

pub(crate) fn read_outcome(
    result: Result<String, keyring::Error>,
) -> Result<Option<Token>, KeychainError> {
    match result {
        Ok(secret) => Ok(Some(Token::new(secret))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(KeychainError::Unreadable),
    }
}

pub(crate) fn write_outcome(result: Result<(), keyring::Error>) -> Result<(), KeychainError> {
    result.map_err(|_| KeychainError::Unavailable)
}

pub(crate) fn delete_outcome(result: &Result<(), keyring::Error>) -> Result<(), KeychainError> {
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(KeychainError::Refused),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Removal {
    Keep,
    Delete,
    Refused,
}

pub(crate) fn removal(read: &Result<String, keyring::Error>, issued_for: &Token) -> Removal {
    match read {
        Ok(secret) if secret == issued_for.expose() => Removal::Delete,
        Ok(_) | Err(keyring::Error::NoEntry) => Removal::Keep,
        Err(_) => Removal::Refused,
    }
}

impl CredentialStore for KeyringStore {
    fn read(&self) -> Result<Option<Token>, KeychainError> {
        match Self::entry() {
            Ok(entry) => read_outcome(entry.get_password()),
            Err(error) => read_outcome(Err(error)),
        }
    }

    fn write(&self, token: &Token) -> Result<(), KeychainError> {
        let result = Self::entry().and_then(|entry| entry.set_password(token.expose()));
        write_outcome(result)
    }

    fn delete(&self, issued_for: &Token) -> Result<(), KeychainError> {
        let entry = match Self::entry() {
            Ok(entry) => entry,
            Err(error) => return delete_outcome(&Err(error)),
        };
        match removal(&entry.get_password(), issued_for) {
            Removal::Keep => Ok(()),
            Removal::Refused => Err(KeychainError::Refused),
            Removal::Delete => delete_outcome(&entry.delete_credential()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn platform_failure() -> keyring::Error {
        keyring::Error::NoStorageAccess("denied".into())
    }

    #[test]
    fn read_outcome_wraps_a_secret_in_a_token() {
        let token = read_outcome(Ok("secret".to_owned())).unwrap_or(None);
        assert_eq!(
            token.map(|t| t.expose().to_owned()),
            Some("secret".to_owned())
        );
    }

    #[test]
    fn read_outcome_maps_a_missing_entry_to_none() {
        assert!(matches!(
            read_outcome(Err(keyring::Error::NoEntry)),
            Ok(None)
        ));
    }

    #[test]
    fn read_outcome_maps_other_errors_to_unreadable() {
        assert_eq!(
            read_outcome(Err(platform_failure())).err(),
            Some(KeychainError::Unreadable)
        );
    }

    #[test]
    fn write_outcome_maps_errors_to_unavailable() {
        assert_eq!(write_outcome(Ok(())), Ok(()));
        assert_eq!(
            write_outcome(Err(platform_failure())),
            Err(KeychainError::Unavailable)
        );
    }

    #[test]
    fn delete_outcome_treats_a_missing_entry_as_done() {
        assert_eq!(delete_outcome(&Ok(())), Ok(()));
        assert_eq!(delete_outcome(&Err(keyring::Error::NoEntry)), Ok(()));
    }

    #[test]
    fn removal_deletes_only_the_entry_that_holds_the_rejected_value() {
        let rejected = Token::new("old".to_owned());
        assert_eq!(removal(&Ok("old".to_owned()), &rejected), Removal::Delete);
        assert_eq!(removal(&Ok("new".to_owned()), &rejected), Removal::Keep);
        assert_eq!(
            removal(&Err(keyring::Error::NoEntry), &rejected),
            Removal::Keep
        );
        assert_eq!(
            removal(&Err(platform_failure()), &rejected),
            Removal::Refused
        );
    }

    #[test]
    fn delete_outcome_maps_other_errors_to_refused() {
        assert_eq!(
            delete_outcome(&Err(platform_failure())),
            Err(KeychainError::Refused)
        );
    }
}
