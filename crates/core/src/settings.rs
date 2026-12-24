//! The settings file, and values that a single book replaces.

use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result, image::Fit};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enhance: Enhance,
    pub view: View,
    pub reading: Reading,
    pub library: Library,
    pub web: Web,
    pub commands: Vec<Command>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Enhance {
    pub enabled: bool,
    pub auto_level: bool,
    pub target_white: u8,
    pub target_black: u8,
    /// 0 = same for the whole book, 1 = each page on its own.
    pub page_adapt: f32,
    pub color_pages: bool,
    pub gamma: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub sharpness: f32,
}

impl Default for Enhance {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_level: true,
            target_white: 255,
            target_black: 0,
            page_adapt: 0.3,
            color_pages: false,
            gamma: 1.0,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            sharpness: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Rtl,
    Ltr,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    pub fit: Fit,
    pub allow_upscale: bool,
    pub spread: bool,
    pub direction: Direction,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenAt {
    #[default]
    Resume,
    Start,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reading {
    pub open_at: OpenAt,
    pub pages_per_second: f32,
    /// Memory for pages that the UI has ready, in MiB: a quarter for JPEGs, the rest for decoded pages.
    pub prepared_mb: u32,
}

impl Default for Reading {
    fn default() -> Self {
        Self { open_at: OpenAt::Resume, pages_per_second: 50.0, prepared_mb: 256 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Library {
    /// Folders that hold the books.
    pub roots: Vec<PathBuf>,
    pub allow_delete_from_web: bool,
}

/// For `comieye serve`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Web {
    pub address: SocketAddr,
    /// Names that browsers may use for comieye. IP addresses and `localhost` always work.
    pub hosts: Vec<String>,
    pub idle_exit_minutes: u32,
}

impl Default for Web {
    fn default() -> Self {
        Self { address: (Ipv4Addr::LOCALHOST, 8424).into(), hosts: vec![], idle_exit_minutes: 30 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub name: String,
    pub run: Vec<String>,
}

impl Settings {
    /// A missing file means the defaults.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let bad = |e: String| Error::Settings(format!("{}: {e}", path.display()));
        let s: Self = toml::from_str(&text).map_err(|e| bad(e.to_string()))?;
        s.for_book(&Overrides::new()).map_err(|e| bad(e.to_string()))?;
        if let Some(r) = s.library.roots.iter().find(|r| !r.is_absolute()) {
            return Err(bad(format!("write the full path of the library folder {}", r.display())));
        }
        for (i, r) in s.library.roots.iter().enumerate() {
            if s.library.roots.iter().enumerate().any(|(k, other)| k != i && r.starts_with(other)) {
                return Err(bad(format!(
                    "the library folder {} is already part of another one",
                    r.display()
                )));
            }
        }
        if let Some(c) = s.commands.iter().find(|c| c.run.is_empty()) {
            return Err(bad(format!("the command \"{}\" has nothing to run", c.name)));
        }
        if let Some(h) = s.web.hosts.iter().find(|h| h.is_empty() || h.contains([':', '/', '*', ' '])) {
            return Err(bad(format!(
                "write only the name in hosts, such as \"comics.example.org\", not \"{h}\""
            )));
        }
        if !(1..=1440).contains(&s.web.idle_exit_minutes) {
            return Err(bad("idle_exit_minutes must be from 1 to 1440".into()));
        }
        Ok(s)
    }
}

/// Values set for one book, by the names used in the settings file, such as `view.fit`.
pub type Overrides = BTreeMap<String, Value>;

/// Every value that a book can have on its own.
pub const BOOK_KEYS: [&str; 17] = [
    "enhance.enabled",
    "enhance.auto_level",
    "enhance.target_white",
    "enhance.target_black",
    "enhance.page_adapt",
    "enhance.color_pages",
    "enhance.gamma",
    "enhance.brightness",
    "enhance.contrast",
    "enhance.saturation",
    "enhance.sharpness",
    "view.fit",
    "view.allow_upscale",
    "view.spread",
    "view.direction",
    "view.shift",
    "reading.open_at",
];

/// What applies to one book: its own value if set, otherwise the global one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookSettings {
    pub enhance: Enhance,
    pub view: BookView,
    pub reading: Reading,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookView {
    pub fit: Fit,
    pub allow_upscale: bool,
    pub spread: bool,
    pub direction: Direction,
    /// Moves the pairs of a spread by one page. Exists only per book.
    #[serde(default)]
    pub shift: bool,
}

impl Settings {
    /// Leaves out stored values that do not fit the global ones any more, because the book must still open.
    pub fn for_stored(&self, overrides: &Overrides) -> Result<BookSettings> {
        self.for_book(overrides).or_else(|_| {
            let mut fitting = Overrides::new();
            for (key, value) in overrides {
                fitting.insert(key.clone(), value.clone());
                if self.for_book(&fitting).is_err() {
                    fitting.remove(key);
                }
            }
            self.for_book(&fitting)
        })
    }

    pub fn for_book(&self, overrides: &Overrides) -> Result<BookSettings> {
        let mut all =
            serde_json::json!({ "enhance": self.enhance, "view": self.view, "reading": self.reading });
        for (key, value) in overrides {
            if !BOOK_KEYS.contains(&key.as_str()) {
                return Err(Error::Settings(format!("{key} cannot be set for one book")));
            }
            let (section, name) = key.split_once('.').expect("keys have two parts");
            all[section][name] = value.clone();
        }
        let s: BookSettings = serde_json::from_value(all).map_err(|e| Error::Settings(e.to_string()))?;
        let e = &s.enhance;
        for (name, value, from, to) in [
            ("page_adapt", e.page_adapt, 0.0, 1.0),
            ("gamma", e.gamma, 0.1, 10.0),
            ("brightness", e.brightness, 0.0, 10.0),
            ("contrast", e.contrast, 0.0, 10.0),
            ("saturation", e.saturation, 0.0, 10.0),
            ("sharpness", e.sharpness, 0.0, 10.0),
            ("pages_per_second", s.reading.pages_per_second, 1.0, 1000.0),
            ("prepared_mb", s.reading.prepared_mb as f32, 16.0, 16384.0),
        ] {
            if !(from..=to).contains(&value) {
                return Err(Error::Settings(format!("{name} must be from {from} to {to}")));
            }
        }
        if e.target_black >= e.target_white {
            return Err(Error::Settings("target_black must be below target_white".into()));
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_example_in_the_design_spec_is_the_default() {
        let spec = include_str!("../../../docs/superpowers/specs/2026-12-24-comieye-design.md");
        let toml = spec.split("```toml\n").nth(1).unwrap().split("```").next().unwrap();
        let mut s: Settings = toml::from_str(toml).unwrap();
        assert_eq!(s.commands.remove(0).run, ["xdg-open", "{dir}"]);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn a_stored_value_that_does_not_fit_any_more_is_left_out() {
        let mut global = Settings::default();
        global.enhance.target_white = 90;
        let own = Overrides::from([
            ("enhance.target_black".into(), json!(100)),
            ("view.spread".into(), json!(true)),
        ]);
        assert!(global.for_book(&own).is_err());
        let s = global.for_stored(&own).unwrap();
        assert_eq!((s.enhance.target_black, s.view.spread), (0, true));
    }

    #[test]
    fn each_value_falls_back_on_its_own() {
        let mut global = Settings::default();
        global.view.fit = Fit::Width;
        global.enhance.gamma = 1.2;
        let own =
            Overrides::from([("view.spread".into(), json!(true)), ("enhance.gamma".into(), json!(0.8))]);
        let s = global.for_book(&own).unwrap();
        assert_eq!((s.view.fit, s.view.spread, s.enhance.gamma), (Fit::Width, true, 0.8));
        assert_eq!(s.enhance.page_adapt, 0.3);
        assert!(!global.for_book(&Overrides::new()).unwrap().view.spread);
    }

    #[test]
    fn every_book_key_exists() {
        let s = serde_json::to_value(Settings::default().for_book(&Overrides::new()).unwrap()).unwrap();
        for key in BOOK_KEYS {
            let (section, name) = key.split_once('.').unwrap();
            assert!(!s[section][name].is_null(), "{key}");
        }
    }

    #[test]
    fn wrong_values_are_refused() {
        for (key, value) in [
            ("view.fit", json!("wide")),
            ("enhance.gamma", json!(0)),
            ("enhance.target_black", json!(255)),
            ("enhance.page_adapt", json!(2)),
            ("library.roots", json!([])),
            ("reading.prepared_mb", json!(128)),
            ("nothing", json!(1)),
        ] {
            assert!(Settings::default().for_book(&Overrides::from([(key.into(), value)])).is_err(), "{key}");
        }
    }

    #[test]
    fn mistakes_in_the_file_are_reported_with_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        for text in [
            "[view]\nfit = \"wide\"",
            "[veiw]",
            "[library]\nroots = [\"books\"]",
            "[library]\nroots = [\"/a/b\", \"/a\"]",
            "[enhance]\ngamma = 99.0",
            "[reading]\nprepared_mb = 1",
            "[[commands]]\nname = \"x\"\nrun = []",
            "[web]\naddress = \"192.168.1.20\"",
            "[web]\nhosts = [\"http://comics.example.org\"]",
            "[web]\nidle_exit_minutes = 0",
        ] {
            std::fs::write(&path, text).unwrap();
            let e = Settings::load(&path).unwrap_err().to_string();
            assert!(e.contains("settings.toml"), "{e}");
        }
    }
}
