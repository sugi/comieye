//! Where comieye keeps its files.

use std::{env, path::PathBuf};

use crate::{book::OpenOptions, trash::Place};

#[derive(Clone, Debug)]
pub struct Places {
    pub settings: PathBuf,
    /// Database, thumbnails and locks. Must be on a local disk.
    pub data: PathBuf,
    /// Unpacked solid archives. Can be deleted while comieye is not running.
    pub cache: PathBuf,
    pub trash: Place,
}

impl Places {
    /// `COMIEYE_DATA` puts everything of comieye into one folder, for tests and trials.
    pub fn from_env() -> Self {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let dir = |name: &str, default: &str| {
            let set = env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
            set.unwrap_or_else(|| home.join(default))
        };
        let trash = Place::Folder(dir("XDG_DATA_HOME", ".local/share").join("Trash"));
        // For trials, the two variables together keep books out of the real trash.
        #[cfg(target_os = "macos")]
        let trash = match (env::var_os("COMIEYE_DATA"), env::var_os("XDG_DATA_HOME")) {
            (Some(_), Some(_)) => trash,
            _ => Place::Finder,
        };
        if let Some(d) = env::var_os("COMIEYE_DATA") {
            return Self { trash, ..Self::inside(d.into()) };
        }
        Self {
            settings: dir("XDG_CONFIG_HOME", ".config").join("comieye/settings.toml"),
            data: dir("XDG_DATA_HOME", ".local/share").join("comieye"),
            cache: dir("XDG_CACHE_HOME", ".cache").join("comieye"),
            trash,
        }
    }

    pub fn open_options(&self) -> OpenOptions {
        OpenOptions { temp: self.cache.join("unpacked") }
    }

    pub fn inside(dir: PathBuf) -> Self {
        Self {
            settings: dir.join("settings.toml"),
            cache: dir.join("cache"),
            trash: Place::Folder(dir.join("Trash")),
            data: dir,
        }
    }
}
