//! Claude Code and Codex, pointed at the forwarder and back.
//!
//! Both are switched in the settings every session of theirs reads, so a
//! plain `claude` or `codex`, and the apps that start them, follow the menu.
//! Disconnecting takes out only what connecting put in.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item};

use crate::setup;

const PROVIDER: &str = "portway";
const CLAUDE_URL: &str = "ANTHROPIC_BASE_URL";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Claude,
    Codex,
}

impl Client {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The `[upstreams]` entry this client's requests go through.
    pub fn mount(self) -> &'static str {
        match self {
            Self::Claude => "anthropic",
            Self::Codex => "codex",
        }
    }

    fn endpoint(self, url: &str) -> String {
        format!("{url}/{}", self.mount())
    }

    /// An address connecting wrote, on whichever port the forwarder had then.
    fn wrote(self, url: &str) -> bool {
        url.strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix(self.mount()))
            .and_then(|rest| rest.strip_suffix('/'))
            .is_some_and(|port| port.parse::<u16>().is_ok())
    }

    fn path(self) -> Result<PathBuf, String> {
        match self {
            Self::Claude => setup::claude_path(),
            Self::Codex => Ok(setup::client_dir("CODEX_HOME", ".codex")?.join("config.toml")),
        }
    }

    /// Whether the client's settings name the forwarder at `url`. Settings
    /// that cannot be read are not connected; changing them says why.
    pub fn connected(self, url: &str) -> bool {
        self.path()
            .and_then(|path| self.connected_in(&path, url))
            .unwrap_or(false)
    }

    pub fn connect(self, url: &str) -> Result<(), String> {
        self.connect_in(&self.path()?, url)
    }

    pub fn disconnect(self) -> Result<(), String> {
        self.disconnect_in(&self.path()?)
    }

    fn connected_in(self, path: &Path, url: &str) -> Result<bool, String> {
        let text = setup::read(path)?;
        let text = text.as_deref();
        Ok(match self {
            Self::Claude => {
                claude(text, path)?
                    .get("env")
                    .and_then(|env| env.get(CLAUDE_URL))
                    .and_then(Value::as_str)
                    == Some(&self.endpoint(url))
            }
            Self::Codex => {
                let doc = setup::document(text, path)?;
                doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER)
                    && provider_url(&doc) == Some(&self.endpoint(url))
            }
        })
    }

    fn connect_in(self, path: &Path, url: &str) -> Result<(), String> {
        let old = setup::read(path)?;
        let text = old.as_deref();
        let new = match self {
            Self::Claude => {
                let mut root = claude(text, path)?;
                let env = root
                    .entry("env")
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                    .ok_or_else(|| format!("{}: env가 객체가 아닙니다.", path.display()))?;
                if let Some(other) = env.get(CLAUDE_URL)
                    && !other.as_str().is_some_and(|url| self.wrote(url))
                {
                    return Err(format!(
                        "Claude Code가 이미 다른 주소를 쓰고 있어 바꾸지 않았습니다.\n\n{CLAUDE_URL} = {other}\n{}",
                        path.display()
                    ));
                }
                env.insert(CLAUDE_URL.into(), self.endpoint(url).into());
                pretty(&root)?
            }
            Self::Codex => {
                let doc = setup::document(text, path)?;
                if let Some(other) = doc.get("model_provider").and_then(Item::as_str)
                    && other != PROVIDER
                    && other != "openai"
                {
                    return Err(format!(
                        "Codex가 이미 다른 제공자를 쓰고 있어 바꾸지 않았습니다.\n\nmodel_provider = {other:?}\n{}",
                        path.display()
                    ));
                }
                if let Some(other) = provider_url(&doc)
                    && !self.wrote(other)
                {
                    return Err(format!(
                        "Codex에 주소가 다른 {PROVIDER} 제공자가 이미 있어 바꾸지 않았습니다.\n\nbase_url = {other:?}\n{}",
                        path.display()
                    ));
                }
                setup::codex_settings(text, path, url)?
            }
        };
        write(path, old.as_deref(), &new)
    }

    fn disconnect_in(self, path: &Path) -> Result<(), String> {
        let Some(old) = setup::read(path)? else {
            return Ok(());
        };
        let new = match self {
            Self::Claude => {
                let mut root = claude(Some(&old), path)?;
                let Some(env) = root.get_mut("env").and_then(Value::as_object_mut) else {
                    return Ok(());
                };
                if !env
                    .get(CLAUDE_URL)
                    .and_then(Value::as_str)
                    .is_some_and(|url| self.wrote(url))
                {
                    return Ok(());
                }
                env.shift_remove(CLAUDE_URL);
                if env.is_empty() {
                    root.shift_remove("env");
                }
                pretty(&root)?
            }
            Self::Codex => {
                let mut doc = setup::document(Some(&old), path)?;
                if !provider_url(&doc).is_some_and(|url| self.wrote(url)) {
                    return Ok(());
                }
                if doc.get("model_provider").and_then(Item::as_str) == Some(PROVIDER) {
                    // A comment above the key means it was there before, and
                    // the one value connecting replaces is the default.
                    let commented = doc
                        .key("model_provider")
                        .and_then(|key| key.leaf_decor().prefix()?.as_str())
                        .is_some_and(|prefix| prefix.contains('#'));
                    if commented {
                        doc["model_provider"] = toml_edit::value("openai");
                    } else {
                        doc.remove("model_provider");
                    }
                }
                if let Some(providers) = doc
                    .get_mut("model_providers")
                    .and_then(Item::as_table_like_mut)
                {
                    providers.remove(PROVIDER);
                    if providers.is_empty() {
                        doc.remove("model_providers");
                    }
                }
                doc.to_string()
            }
        };
        write(path, Some(&old), &new)
    }
}

/// Put `new` at `path`, with what it replaces kept beside it.
fn write(path: &Path, old: Option<&str>, new: &str) -> Result<(), String> {
    if let Some(old) = old {
        let mut backup = path.as_os_str().to_os_string();
        backup.push(".portway-backup");
        setup::replace(Path::new(&backup), old)?;
    } else if let Some(parent) = path.parent() {
        crate::store::ensure_dir(parent)?;
    }
    setup::replace(path, new)
}

/// Where the provider under our name points, if there is one.
fn provider_url(doc: &DocumentMut) -> Option<&str> {
    doc.get("model_providers")?
        .get(PROVIDER)?
        .get("base_url")?
        .as_str()
}

fn claude(text: Option<&str>, path: &Path) -> Result<Map<String, Value>, String> {
    serde_json::from_str(text.unwrap_or("{}"))
        .map_err(|err| format!("{}: 올바른 JSON이 아닙니다: {err}", path.display()))
}

fn pretty(root: &Map<String, Value>) -> Result<String, String> {
    serde_json::to_string_pretty(root)
        .map(|text| text + "\n")
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::scratch::Scratch;
    use super::*;

    const URL: &str = "http://127.0.0.1:8787";

    #[test]
    fn claude_round_trip_keeps_everything_else_in_order() {
        let dir = Scratch::new("claude");
        let path = dir.join("settings.json");
        let old = "{\n  \"zeta\": 1,\n  \"env\": {\n    \"B\": \"2\",\n    \"A\": \"1\"\n  },\n  \"alpha\": []\n}\n";
        fs::write(&path, old).unwrap();
        Client::Claude.connect_in(&path, URL).unwrap();
        assert!(Client::Claude.connected_in(&path, URL).unwrap());
        assert_eq!(
            fs::read_to_string(dir.join("settings.json.portway-backup")).unwrap(),
            old
        );
        Client::Claude.disconnect_in(&path).unwrap();
        assert!(!Client::Claude.connected_in(&path, URL).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
    }

    #[test]
    fn codex_round_trip_keeps_comments_and_other_providers() {
        let dir = Scratch::new("codex");
        let path = dir.join("config.toml");
        let old = "# mine\nmodel = \"gpt\" # fast\n\n[model_providers.other]\nname = \"other\"\n\n[tui]\ntheme = \"x\"\n";
        fs::write(&path, old).unwrap();
        Client::Codex.connect_in(&path, URL).unwrap();
        assert!(Client::Codex.connected_in(&path, URL).unwrap());
        let on: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on["model_provider"].as_str(), Some("portway"));
        assert_eq!(
            on["model_providers"]["portway"]["requires_openai_auth"].as_bool(),
            Some(true)
        );
        Client::Codex.disconnect_in(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
    }

    #[test]
    fn a_comment_on_the_default_provider_survives() {
        let dir = Scratch::new("comment");
        let path = dir.join("config.toml");
        let old = "# mine\nmodel_provider = \"openai\"\n";
        fs::write(&path, old).unwrap();
        Client::Codex.connect_in(&path, URL).unwrap();
        Client::Codex.disconnect_in(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
    }

    #[test]
    fn missing_files_are_created_and_left_empty_of_ours() {
        let dir = Scratch::new("missing");
        for (client, name) in [
            (Client::Claude, "a/settings.json"),
            (Client::Codex, "b/config.toml"),
        ] {
            let path = dir.join(name);
            client.disconnect_in(&path).unwrap();
            assert!(!path.exists());
            client.connect_in(&path, URL).unwrap();
            assert!(client.connected_in(&path, URL).unwrap());
            client.disconnect_in(&path).unwrap();
            let left = fs::read_to_string(&path).unwrap();
            assert!(
                !left.contains("portway") && !left.contains("127.0.0.1"),
                "{left}"
            );
        }
    }

    #[test]
    fn someone_elses_endpoint_is_neither_replaced_nor_removed() {
        let dir = Scratch::new("other");
        for (client, name, text) in [
            (
                Client::Claude,
                "settings.json",
                r#"{"env":{"ANTHROPIC_BASE_URL":"https://proxy.example"}}"#,
            ),
            (Client::Codex, "config.toml", "model_provider = \"azure\"\n"),
            (
                Client::Codex,
                "config.toml",
                "model_provider = \"portway\"\n[model_providers.portway]\nbase_url = \"http://100.64.0.1:8788/codex\"\n",
            ),
        ] {
            let path = dir.join(name);
            fs::write(&path, text).unwrap();
            assert!(client.connect_in(&path, URL).is_err());
            client.disconnect_in(&path).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn a_new_port_replaces_our_old_one() {
        let dir = Scratch::new("port");
        for (client, name) in [
            (Client::Claude, "settings.json"),
            (Client::Codex, "config.toml"),
        ] {
            let path = dir.join(name);
            client.connect_in(&path, "http://127.0.0.1:9999").unwrap();
            assert!(!client.connected_in(&path, URL).unwrap());
            client.connect_in(&path, URL).unwrap();
            assert!(client.connected_in(&path, URL).unwrap());
        }
    }

    #[test]
    fn malformed_settings_are_left_alone() {
        let dir = Scratch::new("malformed");
        for (client, name) in [
            (Client::Claude, "settings.json"),
            (Client::Codex, "config.toml"),
        ] {
            let path = dir.join(name);
            fs::write(&path, "{ not = [").unwrap();
            assert!(client.connect_in(&path, URL).is_err());
            assert!(client.disconnect_in(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "{ not = [");
        }
    }
}
