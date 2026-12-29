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
        let set = |name: &str| env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        #[cfg(not(windows))]
        let [config, data, cache] = [".config", ".local/share", ".cache"]
            .map(|d| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(d));
        // Settings follow the user to other computers, and the rest stays here.
        #[cfg(windows)]
        let [config, data, cache] =
            [("APPDATA", ""), ("LOCALAPPDATA", ""), ("LOCALAPPDATA", r"comieye\cache")]
                .map(|(name, below)| set(name).unwrap_or_default().join(below));
        let dir = |name: &str, default: PathBuf| set(name).unwrap_or(default);
        let data = dir("XDG_DATA_HOME", data);
        let trash = Place::Folder(data.join("Trash"));
        // For trials, the two variables together keep books out of the real trash.
        #[cfg(any(target_os = "macos", windows))]
        let trash = match (env::var_os("COMIEYE_DATA"), env::var_os("XDG_DATA_HOME")) {
            (Some(_), Some(_)) => trash,
            _ => Place::System,
        };
        if let Some(d) = env::var_os("COMIEYE_DATA") {
            return Self { trash, ..Self::inside(d.into()) };
        }
        Self {
            settings: dir("XDG_CONFIG_HOME", config).join("comieye/settings.toml"),
            data: data.join("comieye"),
            cache: dir("XDG_CACHE_HOME", cache).join("comieye"),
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
