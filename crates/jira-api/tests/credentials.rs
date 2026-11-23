#![allow(clippy::unwrap_used)]

use jira_api::{Credentials, LoopbackHttp, Site, SiteError, Token};

fn parse(raw: &str) -> Result<Site, SiteError> {
    Site::parse(raw, LoopbackHttp::Refused)
}

#[test]
fn site_is_trimmed_lowercased_and_stripped_of_one_slash() {
    let site = parse("  HTTPS://Acme-Labs.Atlassian.NET/ ").unwrap();

    assert_eq!(site.as_str(), "https://acme-labs.atlassian.net");
    assert_eq!(site.host(), "acme-labs.atlassian.net");
}

#[test]
fn site_accepts_a_port() {
    let site = parse("https://host:8443").unwrap();

    assert_eq!(site.as_str(), "https://host:8443");
}

#[test]
fn site_builds_urls_from_a_path_and_query() {
    let site = parse("https://acme-labs.atlassian.net").unwrap();

    assert_eq!(
        site.url("/rest/api/3/myself"),
        "https://acme-labs.atlassian.net/rest/api/3/myself"
    );
}

#[test]
fn site_refuses_what_is_not_a_bare_origin() {
    for raw in [
        "https://acme-labs.atlassian.net//",
        "https://acme-labs.atlassian.net/jira",
        "https://acme-labs.atlassian.net/?a=1",
        "https://acme-labs.atlassian.net/#top",
        "https://user:pw@acme-labs.atlassian.net",
        "acme-labs",
        "ftp://acme-labs.atlassian.net",
        "http://acme-labs.atlassian.net",
        "",
        "   ",
    ] {
        assert!(parse(raw).is_err(), "{raw} was accepted");
    }
}

#[test]
fn http_to_loopback_needs_the_allowance() {
    for raw in ["http://127.0.0.1:8787", "http://localhost:8080"] {
        assert!(
            Site::parse(raw, LoopbackHttp::Allowed).is_ok(),
            "{raw} refused"
        );
        assert!(
            Site::parse(raw, LoopbackHttp::Refused).is_err(),
            "{raw} accepted"
        );
    }
}

#[test]
fn http_to_a_remote_host_is_refused_even_when_loopback_is_allowed() {
    let error = Site::parse("http://acme-labs.atlassian.net", LoopbackHttp::Allowed);

    assert!(error.is_err());
}

#[test]
fn token_debug_hides_the_secret() {
    let token = Token::new("tok-SECRET");

    assert_eq!(format!("{token:?}"), "Token(***)");
    assert_eq!(token.expose(), "tok-SECRET");
}

#[test]
fn a_blank_token_is_blank() {
    assert!(Token::new("   ").is_blank());
    assert!(!Token::new("x").is_blank());
}

#[test]
fn credentials_debug_hides_the_token() {
    let site = parse("https://acme-labs.atlassian.net").unwrap();
    let credentials = Credentials::new(site, "ana.ruiz@acme-labs.test", Token::new("tok-SECRET"));

    assert!(!format!("{credentials:?}").contains("tok-SECRET"));
}
