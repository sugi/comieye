//! Where comieye keeps its files.

use std::{env, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Places {
    pub settings: PathBuf,
    /// Database, thumbnails and locks. Must be on a local disk.
    pub data: PathBuf,
    /// Unpacked solid archives. Can be deleted while comieye is not running.
    pub cache: PathBuf,
}

impl Places {
    /// `COMIEYE_DATA` puts everything into one folder, for tests and trials.
    pub fn from_env() -> Self {
        if let Some(d) = env::var_os("COMIEYE_DATA") {
            return Self::inside(d.into());
        }
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let dir = |name: &str, default: &str| {
            let set = env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
            set.unwrap_or_else(|| home.join(default)).join("comieye")
        };
        Self {
            settings: dir("XDG_CONFIG_HOME", ".config").join("settings.toml"),
            data: dir("XDG_DATA_HOME", ".local/share"),
            cache: dir("XDG_CACHE_HOME", ".cache"),
        }
    }

    pub fn inside(dir: PathBuf) -> Self {
        Self { settings: dir.join("settings.toml"), cache: dir.join("cache"), data: dir }
    }
}
