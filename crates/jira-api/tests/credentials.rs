#![allow(clippy::unwrap_used)]

use jira_api::{Credentials, LoopbackHttp, Site, SiteError, Token, shows_atlassian_suffix};

fn parse(raw: &str) -> Result<Site, SiteError> {
    Site::parse(raw, LoopbackHttp::Refused)
}

fn resolved(raw: &str, loopback: LoopbackHttp) -> String {
    Site::parse(raw, loopback)
        .unwrap_or_else(|error| panic!("{raw:?} was refused: {error}"))
        .as_str()
        .to_owned()
}

fn label(length: usize) -> String {
    "a".repeat(length)
}

const BOTH: [LoopbackHttp; 2] = [LoopbackHttp::Allowed, LoopbackHttp::Refused];

#[test]
fn three_forms_of_one_site_resolve_to_the_same_site() {
    for loopback in BOTH {
        for raw in [
            "acme-labs",
            "acme-labs.atlassian.net",
            "https://acme-labs.atlassian.net",
        ] {
            let site = Site::parse(raw, loopback).unwrap();

            assert_eq!(site.as_str(), "https://acme-labs.atlassian.net");
            assert_eq!(site.host(), "acme-labs.atlassian.net");
            assert_eq!(site.authority(), "acme-labs.atlassian.net");
        }
    }
}

#[test]
fn valid_values_resolve_to_the_site_they_stand_for() {
    let long_label = label(63);
    let long_host = format!("{}.{}.{}.{}", label(63), label(63), label(63), label(61));
    assert_eq!(long_host.len(), 253);
    let cases = [
        ("acme-labs", "https://acme-labs.atlassian.net"),
        ("Acme-Labs/", "https://acme-labs.atlassian.net"),
        (
            "acme-labs.atlassian.net:8443",
            "https://acme-labs.atlassian.net:8443",
        ),
        ("foo.bar.atlassian.net", "https://foo.bar.atlassian.net"),
        ("jira.example.com/v1.2?x=1", "https://jira.example.com"),
        (
            "  https://ACME-labs.atlassian.net/jira/software#top  ",
            "https://acme-labs.atlassian.net",
        ),
        ("acme-labs?x=1", "https://acme-labs.atlassian.net"),
        ("acme-labs#top", "https://acme-labs.atlassian.net"),
        (
            "https://acme-labs.atlassian.net/@me",
            "https://acme-labs.atlassian.net",
        ),
        ("https://localhost", "https://localhost"),
        ("123", "https://123.atlassian.net"),
        (&long_label, &format!("https://{long_label}.atlassian.net")),
        (&long_host, &format!("https://{long_host}")),
    ];
    for loopback in BOTH {
        for (raw, expected) in cases {
            assert_eq!(resolved(raw, loopback), expected, "{raw:?}");
        }
    }
}

#[test]
fn a_port_is_read_as_decimal_and_a_default_port_is_kept() {
    let cases = [
        (
            "acme-labs.atlassian.net:08443",
            "https://acme-labs.atlassian.net:8443",
        ),
        (
            "https://jira.example.com:443",
            "https://jira.example.com:443",
        ),
        (
            "acme-labs.atlassian.net:65535",
            "https://acme-labs.atlassian.net:65535",
        ),
        (
            "acme-labs.atlassian.net:1",
            "https://acme-labs.atlassian.net:1",
        ),
    ];
    for (raw, expected) in cases {
        assert_eq!(resolved(raw, LoopbackHttp::Refused), expected, "{raw:?}");
    }
}

#[test]
fn the_authority_names_the_host_and_the_port() {
    let plain = parse("acme-labs").unwrap();
    let ported = parse("jira.example.com:8443").unwrap();

    assert_eq!(plain.authority(), "acme-labs.atlassian.net");
    assert_eq!(ported.authority(), "jira.example.com:8443");
    assert_eq!(ported.host(), "jira.example.com");
}

#[test]
fn invalid_values_do_not_name_a_site() {
    let cases = [
        "",
        "   ",
        "acme labs",
        "acme_labs!",
        "acme_labs",
        "-acme",
        "acme-.net",
        "a..b",
        "acme.net.",
        "acme-labs:8080",
        "localhost:8080",
        "acme-labs.atlassian.net:0",
        "acme-labs.atlassian.net:70000",
        "acme-labs.atlassian.net:65536",
        "acme-labs.atlassian.net:999999999999999999999999999999",
        "acme-labs.atlassian.net:",
        "1.2.3.4",
        "https://127.0.0.1",
        "[::1]",
        "https://[::1]",
        "café.example.com",
        "\u{212A}-labs",
        "ftp://acme-labs",
        "https://",
        "https:///x",
        "http://",
        "/x",
        "?x",
        "#x",
        "x://a://me@b",
        "http://acme-labs.atlassian.net",
        "https://123",
    ];
    for loopback in BOTH {
        for raw in cases {
            assert_eq!(
                Site::parse(raw, loopback),
                Err(SiteError::Invalid),
                "{raw:?} under {loopback:?}"
            );
        }
    }
}

#[test]
fn label_and_host_lengths_stop_at_their_limits() {
    let too_long_label = label(64);
    let too_long_host = format!("{}.{}.{}.{}", label(63), label(63), label(63), label(62));
    assert_eq!(too_long_host.len(), 254);

    assert_eq!(parse(&too_long_label), Err(SiteError::Invalid));
    assert_eq!(
        parse(&format!("{too_long_label}.example.com")),
        Err(SiteError::Invalid)
    );
    assert_eq!(parse(&too_long_host), Err(SiteError::Invalid));
}

#[test]
fn credentials_are_found_before_the_scheme_is_judged() {
    let cases = [
        "https://me:secret@acme-labs.atlassian.net",
        "ftp://me:secret@acme-labs",
        "me:secret@acme-labs",
        "http://me:secret@acme-labs.atlassian.net",
        "https://me@acme-labs.atlassian.net/jira",
    ];
    for loopback in BOTH {
        for raw in cases {
            assert_eq!(
                Site::parse(raw, loopback),
                Err(SiteError::Credentials),
                "{raw:?} under {loopback:?}"
            );
        }
    }
}

#[test]
fn an_at_sign_after_the_authority_is_not_credentials() {
    assert_eq!(
        resolved(
            "acme-labs.atlassian.net/@me?a=b@c#d@e",
            LoopbackHttp::Refused
        ),
        "https://acme-labs.atlassian.net"
    );
}

#[test]
fn http_to_loopback_needs_the_allowance() {
    for raw in [
        "http://127.0.0.1:8787",
        "http://localhost:8080",
        "http://localhost",
        "http://127.0.0.1",
        "http://jira.localhost:8080",
    ] {
        assert_eq!(resolved(raw, LoopbackHttp::Allowed), raw.to_owned());
        assert_eq!(
            Site::parse(raw, LoopbackHttp::Refused),
            Err(SiteError::Invalid),
            "{raw} accepted"
        );
    }
}

#[test]
fn http_to_a_remote_host_is_refused_even_when_loopback_is_allowed() {
    let error = Site::parse("http://acme-labs.atlassian.net", LoopbackHttp::Allowed);

    assert_eq!(error, Err(SiteError::Invalid));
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
fn the_field_shows_the_bare_name_only_for_one_label_on_atlassian_net() {
    let cases = [
        ("https://acme-labs.atlassian.net", "acme-labs"),
        (
            "https://foo.bar.atlassian.net",
            "https://foo.bar.atlassian.net",
        ),
        ("https://jira.example.com", "https://jira.example.com"),
        (
            "https://acme-labs.atlassian.net:8443",
            "https://acme-labs.atlassian.net:8443",
        ),
        ("https://atlassian.net", "https://atlassian.net"),
    ];
    for (saved, shown) in cases {
        assert_eq!(parse(saved).unwrap().field_form(), shown, "{saved}");
    }
    let debug = Site::parse("http://127.0.0.1:8080", LoopbackHttp::Allowed).unwrap();
    assert_eq!(debug.field_form(), "http://127.0.0.1:8080");
}

#[test]
fn the_field_as_shown_resolves_back_to_the_same_site() {
    let long = format!("https://{}.atlassian.net", label(63));
    let saved = [
        "https://acme-labs.atlassian.net",
        "https://foo.bar.atlassian.net",
        "https://jira.example.com",
        "https://acme-labs.atlassian.net:8443",
        "https://123.atlassian.net",
        long.as_str(),
    ];
    for raw in saved {
        let site = Site::parse(raw, LoopbackHttp::Allowed).unwrap();
        let again = Site::parse(&site.field_form(), LoopbackHttp::Allowed).unwrap();

        assert_eq!(again, site, "{raw}");
    }
    let debug = Site::parse("http://127.0.0.1:8080", LoopbackHttp::Allowed).unwrap();
    assert_eq!(
        Site::parse(&debug.field_form(), LoopbackHttp::Allowed).unwrap(),
        debug
    );
}

#[test]
fn the_suffix_shows_for_an_empty_value_or_one_with_no_dot_and_no_scheme() {
    for shown in ["", "acme-labs", "  ", "acme labs"] {
        assert!(shows_atlassian_suffix(shown), "{shown:?}");
    }
    for hidden in [
        "acme-labs.",
        "acme-labs.atlassian.net",
        "jira.example.com",
        "https://acme-labs",
        "https://acme-labs.atlassian.net",
        "http://",
    ] {
        assert!(!shows_atlassian_suffix(hidden), "{hidden:?}");
    }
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

#[test]
fn the_browse_address_has_no_double_slash_for_any_site_form() {
    for typed in [
        "acme",
        "acme.atlassian.net",
        "https://acme.atlassian.net",
        "https://acme.atlassian.net/",
    ] {
        let site = parse(typed).unwrap();

        assert_eq!(
            site.url("/browse/CASE-3"),
            "https://acme.atlassian.net/browse/CASE-3",
            "{typed}"
        );
    }
}
