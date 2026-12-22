//! Antigravity CLI (`agy`), pointed at the forwarder and back.
//!
//! It has no settings file for this: it reads an environment variable. The
//! user's own is what the menu changes, and only programs started afterwards
//! see the change. Its Google sign-in is left as it is.

use super::settings;

pub const NAME: &str = "Antigravity CLI";
/// The `[upstreams]` entry its requests go through.
pub const MOUNT: &str = "agy";
pub const VARIABLE: &str = "CLOUD_CODE_URL";

fn endpoint(url: &str) -> String {
    format!("{url}/{MOUNT}")
}

/// Whether the variable's `value` names the forwarder at `url`.
pub fn connected(value: Option<&str>, url: &str) -> bool {
    value == Some(&endpoint(url))
}

/// What to set the variable to, unless its `value` is someone else's.
pub fn connect(value: Option<&str>, url: &str) -> Result<String, String> {
    match value {
        Some(other) if !other.is_empty() && !ours(value) => Err(format!(
            "{NAME}가 이미 다른 주소를 쓰고 있어 바꾸지 않았습니다.\n\n{VARIABLE} = {other:?}"
        )),
        _ => Ok(endpoint(url)),
    }
}

/// Whether connecting set the variable to `value`, so that disconnecting may
/// remove it.
pub fn ours(value: Option<&str>) -> bool {
    value.is_some_and(|url| settings::is_client_url(url, MOUNT))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://127.0.0.1:8787";

    #[test]
    fn an_unset_variable_or_our_old_port_is_replaced() {
        for value in [None, Some(""), Some("http://127.0.0.1:9999/agy")] {
            assert!(!connected(value, URL));
            let new = connect(value, URL).unwrap();
            assert_eq!(new, "http://127.0.0.1:8787/agy");
            assert!(connected(Some(&new), URL) && ours(Some(&new)));
        }
    }

    #[test]
    fn someone_elses_endpoint_is_neither_replaced_nor_removed() {
        for value in [
            "https://daily-cloudcode-pa.googleapis.com",
            "http://127.0.0.1:8787/other",
            "http://100.64.0.1:8788/agy",
        ] {
            assert!(connect(Some(value), URL).is_err(), "{value}");
            assert!(!ours(Some(value)), "{value}");
        }
        assert!(!ours(None));
    }
}
