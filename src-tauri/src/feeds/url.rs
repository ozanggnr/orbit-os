//! Calendar feed URL policy (UI-7a, ADR-0036). A feed URL is typed by the user but fetched by Rust, so it
//! is treated as hostile: https only (`webcal://` is rewritten), no userinfo, no unusual port, and no
//! address that is loopback, private, link-local, CGNAT, multicast, ULA or otherwise not public.
//!
//! The address check runs on every hop on the *resolved* address (see `net.rs`); the host-name checks here
//! are a first filter, not the defence.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

pub const MAX_URL_LEN: usize = 2_048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedUrlError {
    /// Not a URL, too long, or contains control characters or spaces.
    Invalid,
    /// A scheme other than https (after `webcal://` is rewritten).
    NotHttps,
    /// `user:pass@host`.
    Userinfo,
    /// A port other than 443.
    Port,
    /// The host or its literal address is not public.
    Forbidden,
}

/// Parses a typed or pasted feed URL. `webcal://` and `webcals://` become `https://`. The fragment is dropped.
pub fn parse_feed_url(raw: &str) -> Result<Url, FeedUrlError> {
    let text = raw.trim();
    if text.is_empty() || text.len() > MAX_URL_LEN {
        return Err(FeedUrlError::Invalid);
    }
    if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(FeedUrlError::Invalid);
    }
    let rewritten = rewrite_webcal(text);
    let mut url = Url::parse(&rewritten).map_err(|_| FeedUrlError::Invalid)?;
    validate_hop(&url)?;
    url.set_fragment(None);
    Ok(url)
}

fn rewrite_webcal(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    for prefix in ["webcals://", "webcal://"] {
        if lower.starts_with(prefix) {
            return format!("https://{}", &text[prefix.len()..]);
        }
    }
    text.to_owned()
}

/// Checks one URL of a fetch (the first one and every redirect target).
pub fn validate_hop(url: &Url) -> Result<(), FeedUrlError> {
    if url.scheme() != "https" {
        return Err(FeedUrlError::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FeedUrlError::Userinfo);
    }
    if url.port().is_some_and(|port| port != 443) {
        return Err(FeedUrlError::Port);
    }
    match url.host() {
        None => Err(FeedUrlError::Invalid),
        Some(Host::Ipv4(ip)) if is_forbidden_ip(IpAddr::V4(ip)) => Err(FeedUrlError::Forbidden),
        Some(Host::Ipv6(ip)) if is_forbidden_ip(IpAddr::V6(ip)) => Err(FeedUrlError::Forbidden),
        Some(Host::Domain(name)) if is_local_name(name) => Err(FeedUrlError::Forbidden),
        Some(_) => Ok(()),
    }
}

/// Names that only ever mean "this machine or this network". A first filter; the resolved address decides.
fn is_local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || name.ends_with(".internal")
        || name.ends_with(".lan")
        || name.ends_with(".home.arpa")
        || !name.contains('.')
}

/// True for every address a feed must never be fetched from.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => forbidden_v4(v4),
        IpAddr::V6(v6) => forbidden_v6(v6),
    }
}

fn forbidden_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || a == 0
        // CGNAT 100.64.0.0/10
        || (a == 100 && (64..=127).contains(&b))
        // IETF protocol assignments 192.0.0.0/24 and documentation ranges
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        // Benchmarking 198.18.0.0/15
        || (a == 198 && (b == 18 || b == 19))
        // Reserved 240.0.0.0/4
        || a >= 240
}

fn forbidden_v6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }
    let seg = ip.segments();
    // IPv4 embedded in an IPv6 address: judge the IPv4 part.
    if let Some(v4) = ip.to_ipv4_mapped() {
        return forbidden_v4(v4);
    }
    let embedded = |hi: u16, lo: u16| {
        let [a, b] = hi.to_be_bytes();
        let [c, d] = lo.to_be_bytes();
        forbidden_v4(Ipv4Addr::new(a, b, c, d))
    };
    // NAT64 64:ff9b::/96 carries an IPv4 address; the local-use 64:ff9b:1::/48 is never public.
    if seg[0] == 0x0064 && seg[1] == 0xff9b {
        return seg[2..6] != [0, 0, 0, 0] || embedded(seg[6], seg[7]);
    }
    // IPv4-compatible ::a.b.c.d (deprecated)
    if seg[..6] == [0, 0, 0, 0, 0, 0] {
        return true;
    }
    // 6to4 2002::/16 carries an IPv4 address in the next 32 bits
    if seg[0] == 0x2002 {
        return embedded(seg[1], seg[2]);
    }
    // ULA fc00::/7, link-local fe80::/10, site-local fec0::/10
    (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] & 0xffc0) == 0xfec0
        // Teredo 2001::/32 and documentation 2001:db8::/32
        || (seg[0] == 0x2001 && (seg[1] == 0 || seg[1] == 0x0db8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(raw: &str) -> FeedUrlError {
        parse_feed_url(raw).unwrap_err()
    }

    #[test]
    fn https_and_webcal_are_accepted_and_webcal_is_rewritten() {
        let url =
            parse_feed_url("  https://calendar.example.com/ical/abc/basic.ics#frag ").unwrap();
        assert_eq!(
            url.as_str(),
            "https://calendar.example.com/ical/abc/basic.ics"
        );
        let webcal = parse_feed_url("webcal://calendar.example.com/a.ics").unwrap();
        assert_eq!(webcal.scheme(), "https");
        assert_eq!(
            parse_feed_url("WEBCAL://calendar.example.com/a.ics")
                .unwrap()
                .scheme(),
            "https"
        );
        assert_eq!(
            parse_feed_url("webcals://calendar.example.com/a.ics")
                .unwrap()
                .scheme(),
            "https"
        );
    }

    #[test]
    fn plain_http_userinfo_ports_and_junk_are_refused() {
        assert_eq!(
            err("http://calendar.example.com/a.ics"),
            FeedUrlError::NotHttps
        );
        assert_eq!(
            err("ftp://calendar.example.com/a.ics"),
            FeedUrlError::NotHttps
        );
        assert_eq!(
            err("https://user:pw@calendar.example.com/a.ics"),
            FeedUrlError::Userinfo
        );
        assert_eq!(
            err("https://user@calendar.example.com/a.ics"),
            FeedUrlError::Userinfo
        );
        assert_eq!(
            err("https://calendar.example.com:8443/a.ics"),
            FeedUrlError::Port
        );
        assert!(parse_feed_url("https://calendar.example.com:443/a.ics").is_ok());
        assert_eq!(err(""), FeedUrlError::Invalid);
        assert_eq!(err("not a url"), FeedUrlError::Invalid);
        assert_eq!(err("https://exa mple.com/a.ics"), FeedUrlError::Invalid);
        assert_eq!(
            err(&format!("https://a.example.com/{}", "x".repeat(3_000))),
            FeedUrlError::Invalid
        );
    }

    #[test]
    fn local_names_and_literal_addresses_are_refused() {
        for raw in [
            "https://localhost/a.ics",
            "https://printer.local/a.ics",
            "https://router.lan/a.ics",
            "https://intranet/a.ics",
            "https://127.0.0.1/a.ics",
            "https://10.1.2.3/a.ics",
            "https://192.168.0.7/a.ics",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/a.ics",
            "https://[fd00::1]/a.ics",
            "https://[fe80::1]/a.ics",
            "https://[::ffff:127.0.0.1]/a.ics",
        ] {
            assert_eq!(err(raw), FeedUrlError::Forbidden, "{raw}");
        }
    }

    #[test]
    fn every_non_public_range_is_forbidden_and_public_addresses_pass() {
        let forbidden = |s: &str| is_forbidden_ip(s.parse::<IpAddr>().unwrap());
        for bad in [
            "0.0.0.0",
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "100.127.255.255",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.9",
            "198.18.0.1",
            "240.0.0.1",
            "::",
            "::1",
            "ff02::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "::ffff:10.0.0.1",
            "::ffff:7f00:1",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:1",
            "2002:7f00:1::1",
            "2002:c0a8:101::1",
            "2001:db8::1",
            "2001:0:4136:e378::1",
            "::7f00:1",
        ] {
            assert!(forbidden(bad), "{bad} must be forbidden");
        }
        for good in [
            "8.8.8.8",
            "1.1.1.1",
            "142.250.80.46",
            "172.15.0.1",
            "172.32.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "198.17.0.1",
            "198.20.0.1",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
        ] {
            assert!(!forbidden(good), "{good} must be allowed");
        }
    }
}
