use jira_api::Token;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeychainError {
    #[error("the keychain is unavailable")]
    Unavailable,
    #[error("the keychain cannot be read")]
    Unreadable,
    #[error("the keychain refused to remove the entry")]
    Refused,
}

pub trait CredentialStore: Send + Sync {
    fn read(&self) -> Result<Option<Token>, KeychainError>;
    fn write(&self, token: &Token) -> Result<(), KeychainError>;
    fn delete(&self, issued_for: &Token) -> Result<(), KeychainError>;
}
