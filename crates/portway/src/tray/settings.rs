//! The forwarder's own `portway.toml`, and what the menu reads out of it.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;

/// Where the receiver and its console listen on the Mac.
const RECEIVER_PORT: u16 = 8788;
const CONSOLE_PORT: u16 = 8790;

/// Stands in for the address until someone types the real one.
const PLACEHOLDER: &str = "100.x.y.z";

pub fn path(dir: &Path) -> PathBuf {
    dir.join("portway.toml")
}

fn render(receiver: &str) -> String {
    format!(
        "\
# receiver(맥)의 Tailscale 주소를 바꾸려면 아래 두 주소를 고쳐 저장한 뒤
# 트레이 메뉴에서 \"설정 다시 읽기\"를 누르세요.
host = \"127.0.0.1\"
port = 8787

[upstreams]
anthropic = \"http://{receiver}:{RECEIVER_PORT}/anthropic\"
codex = \"http://{receiver}:{RECEIVER_PORT}/codex\"
"
    )
}

/// Write a first `portway.toml`, pointing at `receiver` or at a placeholder.
/// `false` when there already is one, which is left alone.
pub fn create(dir: &Path, receiver: Option<&str>) -> Result<bool, String> {
    let receiver = receiver.unwrap_or(PLACEHOLDER);
    if receiver.is_empty()
        || !receiver
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(format!(
            "receiver 주소가 올바르지 않습니다: {receiver:?} (IP나 이름만 입력하세요)"
        ));
    }
    crate::store::ensure_dir(dir)?;
    let path = path(dir);
    let failed = |err: std::io::Error| format!("{}: {err}", path.display());
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => file
            .write_all(render(receiver).as_bytes())
            .map(|()| true)
            .map_err(failed),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(failed(err)),
    }
}

/// Refuse the file `create` wrote without an address: every request would
/// fail on a name that cannot resolve.
pub(super) fn filled_in(dir: &Path) -> Result<(), String> {
    match fs::read_to_string(path(dir)) {
        Ok(text) if text.contains(PLACEHOLDER) => Err(format!(
            "설정 파일의 {PLACEHOLDER}를 receiver(맥)의 Tailscale 주소로 바꿔 주세요."
        )),
        _ => Ok(()),
    }
}

/// The receiver's web console: the host requests go to, on the console port.
pub fn console_url(config: &Config) -> Option<String> {
    let upstream = config
        .upstream
        .iter()
        .chain(config.upstreams.values())
        .chain(config.models.values())
        .next()?;
    let uri: http::Uri = upstream.parse().ok()?;
    Some(format!("http://{}:{CONSOLE_PORT}/", uri.host()?))
}

/// The address the clients are pointed at.
pub fn client_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

#[cfg(test)]
mod tests {
    use super::super::scratch::Scratch;
    use super::*;

    #[test]
    fn a_created_file_loads_and_names_the_console() {
        let dir = Scratch::new("settings");
        assert_eq!(create(&dir, Some("100.64.0.1")), Ok(true));
        assert_eq!(filled_in(&dir), Ok(()));
        let config: Config = toml::from_str(&fs::read_to_string(path(&dir)).unwrap()).unwrap();
        config.validate(crate::cli::Mode::Forward).unwrap();
        assert_eq!(
            config.upstreams["anthropic"],
            "http://100.64.0.1:8788/anthropic"
        );
        assert_eq!(config.upstreams["codex"], "http://100.64.0.1:8788/codex");
        assert_eq!(
            console_url(&config).as_deref(),
            Some("http://100.64.0.1:8790/")
        );
        assert_eq!(client_url(config.port), "http://127.0.0.1:8787");
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        let dir = Scratch::new("settings-keep");
        fs::write(path(&dir), "port = 1\n").unwrap();
        assert_eq!(create(&dir, Some("100.64.0.1")), Ok(false));
        assert_eq!(fs::read_to_string(path(&dir)).unwrap(), "port = 1\n");
    }

    #[test]
    fn a_missing_address_is_asked_for() {
        let dir = Scratch::new("settings-blank");
        assert_eq!(create(&dir, None), Ok(true));
        assert!(filled_in(&dir).unwrap_err().contains(PLACEHOLDER));
    }

    #[test]
    fn an_address_is_only_a_host() {
        let dir = Scratch::new("settings-bad");
        for bad in ["", "http://100.64.0.1", "100.64.0.1:8788", "a\"b", "a b"] {
            assert!(create(&dir, Some(bad)).is_err(), "{bad:?}");
        }
        assert!(!path(&dir).exists());
    }
}
