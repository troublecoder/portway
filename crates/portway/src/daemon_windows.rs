//! There is no daemon on Windows: `portway-tray` is what runs in the background
//! there. The command line still parses, so each operation says so.

use std::path::Path;

const UNSUPPORTED: &str = "--daemon, --stop, --reload and --status are not supported on Windows; \
     run portway-tray for a background forwarder";

/// Never constructed; `start` is the only way to get one.
pub enum Daemon {}

impl Daemon {
    pub fn fail(&self, _message: &str) -> ! {
        match *self {}
    }

    pub fn ready_with(&self, _console: Option<(&str, &[String])>) {
        match *self {}
    }

    pub fn log_path(&self) -> &Path {
        match *self {}
    }

    pub fn remove_pid_file(&self) {
        match *self {}
    }
}

pub fn start(_dir: &Path) -> Result<Daemon, String> {
    Err(UNSUPPORTED.into())
}

pub fn stop(_dir: &Path) -> Result<String, String> {
    Err(UNSUPPORTED.into())
}

pub fn reload(_dir: &Path) -> Result<String, String> {
    Err(UNSUPPORTED.into())
}

pub fn status(_dir: &Path) -> Result<String, String> {
    Err(UNSUPPORTED.into())
}

pub fn reopen_log(_log: &Path) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
