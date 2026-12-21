use std::fmt;

const ATLASSIAN_SUFFIX: &str = ".atlassian.net";
const LONGEST_HOST: usize = 253;
const LONGEST_LABEL: usize = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopbackHttp {
    Allowed,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SiteError {
    #[error("the site value holds credentials")]
    Credentials,
    #[error("the site value does not name a site")]
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Site {
    base: String,
    host: String,
    port: Option<u16>,
    https: bool,
}

fn holds_credentials(value: &str) -> bool {
    let after_scheme = value.split_once("://").map_or(value, |(_, rest)| rest);
    after_scheme
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|authority| authority.contains('@'))
}

fn split_port(authority: &str) -> Result<(&str, Option<u16>), SiteError> {
    let Some((host, digits)) = authority.rsplit_once(':') else {
        return Ok((authority, None));
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Ok((authority, None));
    }
    match digits
        .parse::<u32>()
        .ok()
        .and_then(|n| u16::try_from(n).ok())
    {
        Some(port) if port > 0 => Ok((host, Some(port))),
        _ => Err(SiteError::Invalid),
    }
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= LONGEST_LABEL
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_host(host: &str) -> bool {
    host.len() <= LONGEST_HOST && host.split('.').all(valid_label)
}

fn looks_like_an_ip(host: &str) -> bool {
    host.rsplit('.')
        .next()
        .is_some_and(|last| !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()))
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1"
}

impl Site {
    pub fn parse(raw: &str, loopback: LoopbackHttp) -> Result<Self, SiteError> {
        let value = raw.trim().to_ascii_lowercase();
        if holds_credentials(&value) {
            return Err(SiteError::Credentials);
        }
        let (scheme, rest) = match value.split_once("://") {
            Some((scheme, rest)) => (Some(scheme), rest),
            None => (None, value.as_str()),
        };
        let https = match scheme {
            None | Some("https") => true,
            Some("http") => false,
            Some(_) => return Err(SiteError::Invalid),
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let (host, port) = split_port(authority)?;
        let is_bare = scheme.is_none() && !authority.contains('.');
        if is_bare && port.is_some() {
            return Err(SiteError::Invalid);
        }
        let loopback_http = !https && loopback == LoopbackHttp::Allowed && is_loopback(host);
        if !https && !loopback_http {
            return Err(SiteError::Invalid);
        }
        if !valid_host(host) {
            return Err(SiteError::Invalid);
        }
        let host = if is_bare {
            format!("{host}{ATLASSIAN_SUFFIX}")
        } else if looks_like_an_ip(host) && !loopback_http {
            return Err(SiteError::Invalid);
        } else {
            host.to_owned()
        };
        let scheme = if https { "https" } else { "http" };
        let base = match port {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        };
        Ok(Self {
            base,
            host,
            port,
            https,
        })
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
    pub fn authority(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    #[must_use]
    pub fn field_form(&self) -> String {
        let label = self.host.strip_suffix(ATLASSIAN_SUFFIX);
        match label {
            Some(label) if self.https && self.port.is_none() && !label.contains('.') => {
                label.to_owned()
            }
            _ => self.base.clone(),
        }
    }

    #[must_use]
    pub fn url(&self, path_and_query: &str) -> String {
        format!("{}{path_and_query}", self.base)
    }
}

#[must_use]
pub fn shows_atlassian_suffix(value: &str) -> bool {
    !value.contains('.') && !value.contains("://")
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
