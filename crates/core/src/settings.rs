//! The settings file, and values that a single book replaces.

use std::{
    collections::BTreeMap,
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use toml_edit::{Array, DocumentMut, Item, Table};

use crate::{Error, Result, image::Fit};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enhance: Enhance,
    pub view: View,
    pub reading: Reading,
    pub library: Library,
    pub web: Web,
    pub keys: Keys,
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

/// Keys of the reader, with the names that browsers give them, such as `ArrowLeft`, `f` or `Ctrl+Shift+Space`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keys {
    pub forward: Vec<String>,
    pub back: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub next_page: Vec<String>,
    pub previous_page: Vec<String>,
    pub first_page: Vec<String>,
    pub last_page: Vec<String>,
    pub scroll_down: Vec<String>,
    pub scroll_up: Vec<String>,
    pub fit: Vec<String>,
    pub enlarge: Vec<String>,
    pub spread: Vec<String>,
    pub shift_pairs: Vec<String>,
    pub direction: Vec<String>,
    pub rotate: Vec<String>,
    pub image_adjustments: Vec<String>,
    pub book_settings: Vec<String>,
    pub full_screen: Vec<String>,
    pub library: Vec<String>,
}

impl Default for Keys {
    fn default() -> Self {
        let key = |name: &str| vec![name.to_string()];
        Self {
            forward: key("Space"),
            back: key("Shift+Space"),
            left: key("ArrowLeft"),
            right: key("ArrowRight"),
            next_page: key("PageDown"),
            previous_page: key("PageUp"),
            first_page: key("Home"),
            last_page: key("End"),
            scroll_down: key("ArrowDown"),
            scroll_up: key("ArrowUp"),
            fit: key("f"),
            enlarge: key("u"),
            spread: key("s"),
            shift_pairs: key("x"),
            direction: key("d"),
            rotate: key("r"),
            image_adjustments: key("a"),
            book_settings: key("o"),
            full_screen: key("F11"),
            library: key("Escape"),
        }
    }
}

impl Keys {
    fn all(&self) -> impl Iterator<Item = &String> {
        [
            &self.forward,
            &self.back,
            &self.left,
            &self.right,
            &self.next_page,
            &self.previous_page,
            &self.first_page,
            &self.last_page,
            &self.scroll_down,
            &self.scroll_up,
            &self.fit,
            &self.enlarge,
            &self.spread,
            &self.shift_pairs,
            &self.direction,
            &self.rotate,
            &self.image_adjustments,
            &self.book_settings,
            &self.full_screen,
            &self.library,
        ]
        .into_iter()
        .flatten()
    }
}

/// Refuses names that no key press can have, because such a key would silently do nothing.
fn check_key(key: &str) -> std::result::Result<(), String> {
    let mut name = key;
    let mut shift = false;
    for modifier in ["Ctrl+", "Alt+", "Shift+"] {
        if let Some(rest) = name.strip_prefix(modifier).filter(|r| !r.is_empty()) {
            name = rest;
            shift = modifier == "Shift+";
        }
    }
    let mut chars = name.chars();
    let is_right = match (chars.next(), chars.next()) {
        (Some(c), None) => {
            !c.is_whitespace() && c.to_lowercase().eq([c]) && !(shift && c.to_uppercase().eq([c]))
        }
        (Some(c), Some(_)) => c.is_ascii_uppercase() && name.chars().all(|c| c.is_ascii_alphanumeric()),
        _ => false,
    };
    if is_right {
        return Ok(());
    }
    Err(format!(
        "there is no key \"{key}\". Write it like \"f\", \"Shift+f\", \"ArrowLeft\" or \"Ctrl+Alt+Space\""
    ))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub name: String,
    pub run: Vec<String>,
}

impl Settings {
    /// A missing file means the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&read(path)?).map_err(|e| Error::Settings(format!("{}: {e}", path.display())))
    }

    fn parse(text: &str) -> Result<Self> {
        let bad = Error::Settings;
        let s: Self = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
        s.for_book(&Overrides::new())?;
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
        s.keys.all().try_for_each(|k| check_key(k)).map_err(bad)?;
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

/// Every value that the settings screen can change. `commands` is not one of them: a command runs any program,
/// so only somebody who can edit the file may define one.
pub const FILE_KEYS: &[&str] = &[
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
    "reading.open_at",
    "reading.pages_per_second",
    "reading.prepared_mb",
    "library.roots",
    "library.allow_delete_from_web",
    "web.address",
    "web.hosts",
    "web.idle_exit_minutes",
    "keys.forward",
    "keys.back",
    "keys.left",
    "keys.right",
    "keys.next_page",
    "keys.previous_page",
    "keys.first_page",
    "keys.last_page",
    "keys.scroll_down",
    "keys.scroll_up",
    "keys.fit",
    "keys.enlarge",
    "keys.spread",
    "keys.shift_pairs",
    "keys.direction",
    "keys.rotate",
    "keys.image_adjustments",
    "keys.book_settings",
    "keys.full_screen",
    "keys.library",
];

fn read(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => Ok(r?),
    }
}

/// Changes one value in the settings file and leaves the rest of it alone, comments too. `None` goes back to the
/// default. A file or a value with a mistake is refused, and then the file stays as it was.
pub fn store(path: &Path, key: &str, value: Option<&Value>) -> Result<Settings> {
    let Some((section, name)) = key.split_once('.').filter(|_| FILE_KEYS.contains(&key)) else {
        return Err(Error::Settings(format!("{key} can only be changed in the settings file")));
    };
    // A mistake that is already there is reported with the name of the file.
    Settings::load(path)?;
    let mut file: DocumentMut = read(path)?.parse().map_err(|e| Error::Settings(format!("{e}")))?;
    match value {
        Some(v) => {
            if !file.contains_key(section) {
                let mut table = Table::new();
                // Comments at the end of the file stay above the new section.
                let end = file.trailing().as_str().unwrap_or_default().to_owned();
                if !(file.is_empty() && end.is_empty()) {
                    table.decor_mut().set_prefix(format!("{end}\n"));
                }
                file.set_trailing("");
                file.insert(section, Item::Table(table));
            }
            let table = &mut file[section];
            let table = table.as_table_like_mut().expect("checked above");
            let mut new = to_toml(v)?;
            match table.get_mut(name).and_then(Item::as_value_mut) {
                Some(old) => {
                    // The comment behind the value.
                    *new.decor_mut() = old.decor().clone();
                    *old = new;
                }
                None => {
                    table.insert(name, Item::Value(new));
                }
            }
        }
        None => {
            if let Some(table) = file.get_mut(section).and_then(Item::as_table_like_mut) {
                table.remove(name);
            }
        }
    }
    let text = file.to_string();
    let settings = Settings::parse(&text)?;
    replace(path, &text)?;
    Ok(settings)
}

fn to_toml(v: &Value) -> Result<toml_edit::Value> {
    Ok(match v {
        Value::Bool(b) => (*b).into(),
        Value::String(s) => s.into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64().unwrap_or(f64::NAN).into(),
        },
        Value::Array(all) => {
            let mut list = Array::new();
            // Paths get a line each, and keys stay together.
            let several = all.len() > 1
                && all.iter().any(|v| v.as_str().is_some_and(|s| s.contains('/') && s.len() > 1));
            for v in all {
                let mut v = to_toml(v)?;
                if several {
                    v.decor_mut().set_prefix("\n  ");
                }
                list.push_formatted(v);
            }
            if several {
                list.set_trailing("\n");
                list.set_trailing_comma(true);
            }
            list.into()
        }
        Value::Null | Value::Object(_) => return Err(Error::Settings("this value cannot be stored".into())),
    })
}

/// Nobody ever sees half a file. A link stays a link.
fn replace(path: &Path, text: &str) -> Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let folder = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)?;
    let new = folder.join(format!(".settings.toml.{}", std::process::id()));
    let written = (|| {
        fs::write(&new, text)?;
        if let Ok(m) = fs::metadata(&path) {
            fs::set_permissions(&new, m.permissions())?;
        }
        fs::File::open(&new)?.sync_all()?;
        fs::rename(&new, &path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    Ok(written?)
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
    pub fn for_stored(&self, overrides: &Overrides) -> Result<BookSettings> {
        self.for_book(&self.fitting(overrides))
    }

    /// Leaves out stored values that do not fit the global ones any more. They must keep neither the book from
    /// opening nor its other values from being changed.
    pub fn fitting(&self, overrides: &Overrides) -> Overrides {
        if self.for_book(overrides).is_ok() {
            return overrides.clone();
        }
        let mut fitting = Overrides::new();
        for (key, value) in overrides {
            fitting.insert(key.clone(), value.clone());
            if self.for_book(&fitting).is_err() {
                fitting.remove(key);
            }
        }
        fitting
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
    fn the_values_in_the_documentation_are_the_defaults() {
        let text = include_str!("../../../docs/settings.md");
        let toml = text.split("```toml\n").nth(1).unwrap().split("```").next().unwrap();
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
    fn storing_a_value_keeps_the_rest_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (path, link) = (dir.path().join("real.toml"), dir.path().join("settings.toml"));
        let text = "# mine\n[view]\nspread = false # not on this screen\nfit = \"width\"\n\n\
                    [[commands]]\nname = \"x\"\nrun = [\"y\"]\n";
        fs::write(&path, text).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let s = store(&link, "view.spread", Some(&json!(true))).unwrap();
        assert!(s.view.spread && s.view.fit == Fit::Width);
        assert_eq!(fs::read_to_string(&path).unwrap(), text.replace("false", "true"));
        assert!(link.is_symlink());

        let roots = json!(["/a \"b\"", "/c"]);
        assert_eq!(store(&link, "library.roots", Some(&roots)).unwrap().library.roots.len(), 2);
        assert_eq!(store(&link, "view.fit", None).unwrap().view.fit, Fit::Both);
        store(&link, "enhance.gamma", Some(&json!(1.25))).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!((s.enhance.gamma, s.commands.len(), s.view.spread), (1.25, 1, true));
        assert_eq!(s.library.roots[0], Path::new("/a \"b\""));
        assert!(fs::read_to_string(&path).unwrap().starts_with("# mine\n"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);

        fs::write(&path, "[view]\nspread = true\n# the end\n").unwrap();
        store(&link, "enhance.gamma", Some(&json!(2))).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "[view]\nspread = true\n# the end\n\n[enhance]\ngamma = 2\n");
    }

    #[test]
    fn a_mistake_leaves_the_file_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/settings.toml");
        for (key, value) in [
            ("enhance.gamma", json!(99)),
            ("library.roots", json!(["books"])),
            ("library.roots", json!(["/a", "/a/b"])),
            ("web.address", json!("here")),
            ("web.hosts", json!(["http://x"])),
            ("view.fit", json!(null)),
            ("commands", json!([])),
            ("commands.run", json!("x")),
        ] {
            assert!(store(&path, key, Some(&value)).is_err(), "{key}");
        }
        assert!(!path.exists());
        assert!(store(&path, "view.spread", Some(&json!(true))).unwrap().view.spread);

        fs::write(&path, "[veiw]").unwrap();
        let e = store(&path, "view.spread", Some(&json!(false))).unwrap_err().to_string();
        assert!(e.contains("settings.toml"), "{e}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "[veiw]");
    }

    #[test]
    fn every_value_except_commands_can_be_stored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut all = json!(Settings::default());
        assert_eq!(all.as_object_mut().unwrap().remove("commands"), Some(json!([])));
        for (section, values) in all.as_object().unwrap() {
            for (name, value) in values.as_object().unwrap() {
                store(&path, &format!("{section}.{name}"), Some(value)).unwrap();
            }
        }
        let text = fs::read_to_string(&path).unwrap();
        for key in [
            "commands",
            "commands.run",
            "commands.0",
            "view",
            "view.",
            "view.nothing",
            "view.shift",
            "view.fit.x",
            "nothing",
            "nothing.fit",
            ".fit",
        ] {
            for value in [Some(json!(true)), None] {
                let e = store(&path, key, value.as_ref()).unwrap_err().to_string();
                assert_eq!(e, format!("{key} can only be changed in the settings file"));
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_book_has_its_own_enhance_view_and_open_at_only() {
        let set = |key: &str, value: &Value| {
            Settings::default().for_book(&Overrides::from([(key.into(), value.clone())]))
        };
        let all = json!(Settings::default().for_book(&Overrides::new()).unwrap());
        for section in ["enhance", "view"] {
            for (name, value) in all[section].as_object().unwrap() {
                set(&format!("{section}.{name}"), value).unwrap();
            }
        }
        assert!(set("view.shift", &json!(true)).unwrap().view.shift);
        assert_eq!(set("reading.open_at", &json!("start")).unwrap().reading.open_at, OpenAt::Start);
        for key in [
            "reading.pages_per_second",
            "reading.prepared_mb",
            "library.roots",
            "web.address",
            "keys.fit",
            "commands",
            "commands.run",
            "view",
            "view.nothing",
            "enhance.shift",
            "nothing",
            "nothing.fit",
        ] {
            let e = set(key, &json!(128)).unwrap_err().to_string();
            assert_eq!(e, format!("{key} cannot be set for one book"));
        }
    }

    #[test]
    fn keys_that_cannot_be_pressed_are_refused() {
        for key in ["f", "あ", "+", "Ctrl++", "?", "Shift+f", "F11", "Ctrl+Alt+Shift+Space", "ArrowLeft"] {
            assert_eq!(check_key(key), Ok(()), "{key}");
        }
        for key in
            ["", " ", "F", "Shift+1", "space", "arrowleft", "Shift+Ctrl+f", "ctrl+f", "Ctrl+", "Page Up"]
        {
            assert!(check_key(key).is_err(), "{key}");
        }
        let s = Settings::parse("[keys]\nforward = [\"j\", \"Space\"]\nfit = []").unwrap();
        assert_eq!((s.keys.forward.len(), s.keys.fit.len(), s.keys.back.len()), (2, 0, 1));
        for action in json!(Keys::default()).as_object().unwrap().keys() {
            let e = Settings::parse(&format!("[keys]\n{action} = [\"j\", \"J\"]")).unwrap_err().to_string();
            assert!(e.starts_with("there is no key \"J\""), "{action}: {e}");
        }
        assert!(Settings::parse("[keys]\nfoward = [\"j\"]").is_err());
    }

    #[test]
    fn wrong_values_are_refused() {
        for (key, value) in [
            ("view.fit", json!("wide")),
            ("enhance.gamma", json!(0)),
            ("enhance.target_black", json!(255)),
            ("enhance.page_adapt", json!(2)),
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
