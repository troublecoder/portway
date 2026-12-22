//! `portway.web` tells `--status` where a daemon's console is. Windows has
//! neither, and its locks would keep others from reading the file, so there is
//! none to claim.

use std::path::Path;

pub const WEB_FILE: &str = "portway.web";

/// Never constructed; `claim` is the only way to get one.
pub enum WebFile {}

impl WebFile {
    pub fn claim(_dir: &Path, _urls: &[String]) -> Result<Option<WebFile>, String> {
        Ok(None)
    }
}

pub fn console_urls(_dir: &Path) -> Vec<String> {
    Vec::new()
}
