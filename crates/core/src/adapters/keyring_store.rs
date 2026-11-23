use jira_api::Token;

use crate::ports::{Account, CredentialStore, KeychainError};

const SERVICE: &str = "jira4manager";

#[derive(Debug, Clone, Copy, Default)]
pub struct KeyringStore;

impl KeyringStore {
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    fn entry(account: &Account) -> Result<keyring::Entry, keyring::Error> {
        keyring::Entry::new(SERVICE, &format!("{} {}", account.site, account.email))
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

impl CredentialStore for KeyringStore {
    fn read(&self, account: &Account) -> Result<Option<Token>, KeychainError> {
        match Self::entry(account) {
            Ok(entry) => read_outcome(entry.get_password()),
            Err(error) => read_outcome(Err(error)),
        }
    }

    fn write(&self, account: &Account, token: &Token) -> Result<(), KeychainError> {
        let result = Self::entry(account).and_then(|entry| entry.set_password(token.expose()));
        write_outcome(result)
    }

    fn delete(&self, account: &Account) -> Result<(), KeychainError> {
        let result = Self::entry(account).and_then(|entry| entry.delete_credential());
        delete_outcome(&result)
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
    fn delete_outcome_maps_other_errors_to_refused() {
        assert_eq!(
            delete_outcome(&Err(platform_failure())),
            Err(KeychainError::Refused)
        );
    }
}
