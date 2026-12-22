//! The forwarder's own `portway.toml`, and the address it gives the clients.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;

/// Where the receiver listens on the Mac.
const RECEIVER_PORT: u16 = 8788;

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
agy = \"http://{receiver}:{RECEIVER_PORT}/agy\"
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

/// The address the clients are pointed at.
pub fn client_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// Whether `url` is a client's address for `mount`, on whichever port the
/// forwarder had when it was written.
pub(super) fn is_client_url(url: &str, mount: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix(mount))
        .and_then(|rest| rest.strip_suffix('/'))
        .is_some_and(|port| port.parse::<u16>().is_ok())
}

/// `Ok` when the file routes `mount`. An older file may lack one, so the
/// error gives the line to add, on the receiver the others use.
pub fn routes(config: &Config, mount: &str) -> Result<(), String> {
    if config.upstreams.contains_key(mount) {
        return Ok(());
    }
    let receiver = config.upstreams.iter().find_map(|(name, url)| {
        url.trim_end_matches('/')
            .strip_suffix(name.as_str())?
            .strip_suffix('/')
    });
    let missing = format!("설정 파일의 [upstreams]에 {mount} 항목이 없습니다.");
    Err(match receiver {
        Some(receiver) => format!(
            "{missing} 아래 줄을 추가해 저장하고 \"설정 다시 읽기\"를 누른 뒤 다시 연결해 주세요.\n\n{mount} = \"{receiver}/{mount}\""
        ),
        None => missing,
    })
}

#[cfg(test)]
mod tests {
    use super::super::scratch::Scratch;
    use super::*;

    #[test]
    fn a_created_file_loads() {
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
        assert_eq!(config.upstreams["agy"], "http://100.64.0.1:8788/agy");
        assert_eq!(client_url(config.port), "http://127.0.0.1:8787");
    }

    #[test]
    fn a_missing_route_is_given_as_the_line_to_add() {
        let config = |text: &str| toml::from_str::<Config>(text).unwrap();
        let old = config("[upstreams]\nanthropic = \"http://mac:8788/anthropic\"\n");
        assert_eq!(routes(&old, "anthropic"), Ok(()));
        let err = routes(&old, "agy").unwrap_err();
        assert!(err.ends_with("agy = \"http://mac:8788/agy\""), "{err}");
        let direct = config("[upstreams]\nanthropic = \"https://api.anthropic.com\"\n");
        assert!(!routes(&direct, "agy").unwrap_err().contains("https"));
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
