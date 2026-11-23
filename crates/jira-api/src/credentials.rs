use std::fmt;

use url::{Host, Url};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopbackHttp {
    Allowed,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    #[error("the site is empty")]
    Empty,
    #[error("the site is not an address")]
    NotAnAddress,
    #[error("the site must start with https://")]
    Scheme,
    #[error("the site must name a host and nothing after it")]
    Shape,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Site {
    base: String,
    host: String,
}

impl Site {
    pub fn parse(raw: &str, loopback: LoopbackHttp) -> Result<Self, SiteError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(SiteError::Empty);
        }
        let url = Url::parse(trimmed).map_err(|_| SiteError::NotAnAddress)?;
        let host = match url.host() {
            Some(Host::Domain(name)) => name.to_owned(),
            Some(Host::Ipv4(address)) => address.to_string(),
            Some(Host::Ipv6(_)) | None => return Err(SiteError::Shape),
        };
        let loopback_host = host == "127.0.0.1" || host == "localhost";
        match url.scheme() {
            "https" => {}
            "http" if loopback == LoopbackHttp::Allowed && loopback_host => {}
            _ => return Err(SiteError::Scheme),
        }
        let bare_path = url.path().is_empty() || url.path() == "/";
        let credentials = !url.username().is_empty() || url.password().is_some();
        if !bare_path || url.query().is_some() || url.fragment().is_some() || credentials {
            return Err(SiteError::Shape);
        }
        let base = match url.port() {
            Some(port) => format!("{}://{host}:{port}", url.scheme()),
            None => format!("{}://{host}", url.scheme()),
        };
        Ok(Self { base, host })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.base
    }

    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[must_use]
    pub fn url(&self, path_and_query: &str) -> String {
        format!("{}{path_and_query}", self.base)
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(***)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub site: Site,
    pub email: String,
    pub token: Token,
}

impl Credentials {
    #[must_use]
    pub fn new(site: Site, email: impl Into<String>, token: Token) -> Self {
        Self {
            site,
            email: email.into(),
            token,
        }
    }
}
