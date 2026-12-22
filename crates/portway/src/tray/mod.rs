//! What the Windows tray app does, apart from drawing it. Nothing here is
//! Windows-only, so all of it is tested wherever the workspace is.

pub mod agy;
pub mod clients;
pub mod forwarder;
pub mod settings;

#[cfg(test)]
mod scratch {
    use std::path::{Path, PathBuf};

    /// A directory of one test's own, removed with it.
    pub struct Scratch(PathBuf);

    impl Scratch {
        pub fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("portway-tray-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl std::ops::Deref for Scratch {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
