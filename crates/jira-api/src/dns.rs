use std::io;
use std::net::SocketAddr;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

use crate::error::NoSuchHost;

const UNIX_MESSAGES: [&str; 4] = [
    "Name or service not known",
    "No address associated with hostname",
    "nodename nor servname provided, or not known",
    "Name does not resolve",
];

const WSAHOST_NOT_FOUND: i32 = 11001;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemLookup;

fn names_no_host(error: &io::Error) -> bool {
    if error.raw_os_error() == Some(WSAHOST_NOT_FOUND) {
        return true;
    }
    let text = error.to_string();
    UNIX_MESSAGES.iter().any(|message| text.contains(message))
}

impl Resolve for SystemLookup {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await;
            match found {
                Ok(addresses) => {
                    let addresses: Vec<SocketAddr> = addresses.collect();
                    Ok(Box::new(addresses.into_iter()) as Addrs)
                }
                Err(error) if names_no_host(&error) => {
                    Err(Box::new(NoSuchHost) as Box<dyn std::error::Error + Send + Sync>)
                }
                Err(error) => Err(Box::new(error) as Box<dyn std::error::Error + Send + Sync>),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unix_resolver_messages_name_no_host() {
        for message in UNIX_MESSAGES {
            let error =
                io::Error::other(format!("failed to lookup address information: {message}"));

            assert!(names_no_host(&error), "{message} was not read as no host");
        }
    }

    #[test]
    fn the_windows_host_not_found_code_names_no_host() {
        assert!(names_no_host(&io::Error::from_raw_os_error(
            WSAHOST_NOT_FOUND
        )));
    }

    #[test]
    fn a_resolver_that_could_not_be_reached_names_no_host_of_nothing() {
        let error = io::Error::other(
            "failed to lookup address information: Temporary failure in name resolution",
        );

        assert!(!names_no_host(&error));
    }
}
