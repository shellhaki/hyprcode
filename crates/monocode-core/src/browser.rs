//! The `browse_page` tool: which calls are valid and which sites need a question.
//! The window beside the chat carries them out.
use serde_json::{json, Value};
use std::net::IpAddr;

/// Not `browser`: OpenCode has a tool, and people have skills, by that name.
pub const TOOL: &str = "browse_page";
/// Sizes a page can be tried in, in CSS pixels.
pub const WIDTHS: std::ops::RangeInclusive<u64> = 320..=1600;
const MAX_TEXT: usize = 4096;

/// Whether the address is this computer.
pub fn local(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn port(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u16>().is_ok_and(|p| p > 0)
}

/// The full address for what the agent wrote, or nothing if it is not one.
/// Only ports, HTTP and HTTPS. Never a search, a file or a name and password.
pub fn address(text: &str) -> Option<String> {
    if port(text) {
        return Some(format!("http://localhost:{text}"));
    }
    if text.len() > MAX_TEXT
        || text
            .chars()
            .any(|c| c.is_whitespace() || crate::toolbox::hidden_char(c) || c == '\\')
    {
        return None;
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => ("http", rest),
        _ => ("", text),
    };
    let host = host(rest)?;
    let scheme = match scheme {
        "" if local(host) => "http",
        "" => "https",
        // Other sites must be private on the way. This computer needs no HTTPS.
        "http" if !local(host) => return None,
        other => other,
    };
    Some(format!("{scheme}://{rest}"))
}

/// The host in `example.com:8080/path`.
fn host(rest: &str) -> Option<&str> {
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = match authority.rsplit_once(':') {
        Some((host, number)) if !authority.ends_with(']') => {
            if !port(number) {
                return None;
            }
            host
        }
        _ => authority,
    };
    valid_host(host).then_some(host)
}

/// ASCII only, so a name with look-alike letters cannot pass for another site.
fn valid_host(host: &str) -> bool {
    if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.eq_ignore_ascii_case("localhost")
        || (host.contains('.')
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            }))
}

/// The name one answer covers: this computer, or one site with or without www.
pub fn site(host: &str) -> String {
    if local(host) {
        return "localhost".into();
    }
    let host = host.to_ascii_lowercase();
    host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
}

/// The site a call opens. Other calls stay on the page that is open.
pub fn opens(input: &Value) -> Option<String> {
    (input["action"] == "open")
        .then(|| input["url"].as_str()?.split_once("://"))
        .flatten()
        .and_then(|(_, rest)| host(rest))
        .map(site)
}

/// Checks a call and keeps only the fields its action uses.
pub fn prepare(input: &Value) -> Result<Value, String> {
    let text = |field: &str| {
        let value = input[field]
            .as_str()
            .ok_or_else(|| format!("Provide {field}"))?;
        if value.len() > MAX_TEXT {
            return Err(format!("{field} is longer than {MAX_TEXT} bytes"));
        }
        Ok(value)
    };
    let control = || {
        input["control"]
            .as_u64()
            .filter(|n| (1..=10_000).contains(n))
            .ok_or("Provide control: a number from the last read")
    };
    let action = input["action"].as_str().unwrap_or_default();
    Ok(match action {
        "open" => {
            let url = address(text("url")?).ok_or(
                "Use a port, a localhost address or an https address, without a name or password",
            )?;
            json!({"action":action, "url":url})
        }
        "read" | "screenshot" | "back" | "reload" => json!({"action":action}),
        "scroll" => {
            let to = input["to"].as_str().unwrap_or("down");
            if !matches!(to, "down" | "up" | "top" | "bottom") {
                return Err("Scroll to down, up, top or bottom".into());
            }
            json!({"action":action, "to":to})
        }
        "resize" => {
            let width = input["width"]
                .as_u64()
                .filter(|w| WIDTHS.contains(w))
                .ok_or("Provide a width from 320 to 1600")?;
            json!({"action":action, "width":width})
        }
        "click" => json!({"action":action, "control":control()?}),
        "type" => json!({
            "action":action, "control":control()?, "text":text("text")?,
            "enter":input["enter"].as_bool().unwrap_or(false),
        }),
        _ => {
            return Err(
                "Use one of: open, read, click, type, scroll, screenshot, back, reload, resize"
                    .into(),
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_never_search_or_accept_credentials() {
        for (typed, expected) in [
            ("3000", "http://localhost:3000"),
            ("localhost:3000", "http://localhost:3000"),
            ("127.0.0.1:5173", "http://127.0.0.1:5173"),
            ("[::1]:8000/path", "http://[::1]:8000/path"),
            ("example.com", "https://example.com"),
            (
                "example.com:8080/a?q=b#c",
                "https://example.com:8080/a?q=b#c",
            ),
            ("https://localhost:3000", "https://localhost:3000"),
            ("localhost.example.com", "https://localhost.example.com"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(expected));
        }
        for bad in [
            "",
            "0",
            "65536",
            "word",
            "two words",
            "example.com/a b",
            "user@host",
            "https://user:pass@example.com",
            "http://example.com",
            "javascript:alert(1)",
            "file:///tmp/a",
            "data:text/html,test",
            "localhost:99999",
            "https://",
            "example..com",
            "127.0.0.999",
            "[::1]:oops",
            "https://ex\u{430}mple.com",
            "https://example.com/\u{202e}",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn one_answer_covers_one_site() {
        let opens = |url: &str| opens(&prepare(&json!({"action":"open","url":url})).unwrap());
        assert_eq!(opens("3000").as_deref(), Some("localhost"));
        assert_eq!(opens("127.0.0.1:8080/a").as_deref(), Some("localhost"));
        assert_eq!(
            opens("https://WWW.Example.com/a").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            opens("localhost.example.com").as_deref(),
            Some("localhost.example.com")
        );
        assert_eq!(super::opens(&json!({"action":"read"})), None);
    }

    #[test]
    fn calls_keep_only_what_their_action_uses() {
        assert_eq!(
            prepare(&json!({"action":"click","control":3,"text":"x"})).unwrap(),
            json!({"action":"click","control":3})
        );
        assert_eq!(prepare(&json!({"action":"scroll"})).unwrap()["to"], "down");
        for bad in [
            json!({}),
            json!({"action":"run","text":"alert(1)"}),
            json!({"action":"open","url":"file:///etc/passwd"}),
            json!({"action":"click"}),
            json!({"action":"click","control":0}),
            json!({"action":"type","control":1}),
            json!({"action":"type","control":1,"text":"a".repeat(MAX_TEXT + 1)}),
            json!({"action":"resize","width":100}),
            json!({"action":"scroll","to":"left"}),
        ] {
            assert!(prepare(&bad).is_err(), "{bad}");
        }
    }
}
