use std::{fs::File, io::Read, os::unix::fs::FileExt, path::Path};

pub use crate::text::{normalize, sort_key};
use crate::{
    Error, Result,
    book::{self, OpenOptions},
    db::Stamp,
};

/// Fields taken from `ComicInfo.xml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub title: String,
    pub series: String,
    pub author: String,
    pub tags: String,
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub pages: usize,
    pub info: Info,
    pub hash: Option<Vec<u8>>,
    pub error: Option<String>,
    not_a_book: bool,
    /// The disk failed or the program is not complete, so the next scan reads the book again.
    pub try_again: bool,
}

impl Analysis {
    /// The value stored in the `status` column.
    pub fn status(&self) -> i64 {
        match (self.not_a_book, &self.error) {
            (true, _) => 2,
            (_, Some(_)) => 1,
            _ => 0,
        }
    }
}

pub fn analyze(path: &Path, stamp: Stamp, options: &OpenOptions) -> Analysis {
    let mut a = Analysis { hash: hash(path, stamp.size).ok(), ..Default::default() };
    match book::open_source(path, options) {
        Ok(s) => {
            a.pages = s.names().len();
            a.info = s.comic_info().map(|x| info(&x)).unwrap_or_default();
        }
        Err(e) => {
            a.not_a_book = matches!(e, Error::NotABook);
            a.try_again = e.is_temporary();
            a.error = Some(e.to_string());
        }
    }
    a
}

const HASHED: u64 = 64 << 10;

/// Of the first and last 64 KB. For a folder, of its first and last page.
pub fn hash(path: &Path, size: i64) -> Result<Vec<u8>> {
    let mut h = blake3::Hasher::new();
    let mut add = |path: &Path| -> Result<()> {
        let f = File::open(path)?;
        let len = f.metadata()?.len();
        let mut b = Vec::new();
        (&f).take(HASHED).read_to_end(&mut b)?;
        h.update(&b);
        b.resize(len.min(HASHED) as usize, 0);
        f.read_exact_at(&mut b, len.saturating_sub(HASHED))?;
        h.update(&b);
        Ok(())
    };
    if path.is_dir() {
        let source = book::open_source(path, &OpenOptions::default())?;
        let names = source.names();
        for n in [names.first(), names.last()].into_iter().flatten() {
            add(&path.join(n))?;
        }
    } else {
        add(path)?;
    }
    h.update(&size.to_le_bytes());
    Ok(h.finalize().as_bytes()[..16].to_vec())
}

fn info(xml: &[u8]) -> Info {
    let text = String::from_utf8_lossy(xml);
    let Ok(doc) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) else {
        return Info::default();
    };
    let get = |names: &[&str]| {
        let mut found: Vec<&str> = Vec::new();
        for n in names {
            let node = doc.root_element().children().find(|c| c.has_tag_name(*n));
            if let Some(t) = node.and_then(|n| n.text()).map(str::trim)
                && !t.is_empty()
                && !found.contains(&t)
            {
                found.push(t);
            }
        }
        found.join(", ")
    };
    Info {
        title: get(&["Title"]),
        series: get(&["Series"]),
        author: get(&["Writer", "Penciller"]),
        tags: get(&["Tags", "Genre"]),
    }
}

pub fn search_text(folder: &str, name: &str, info: [&str; 4]) -> String {
    let path = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
    let parts = std::iter::once(path.as_str()).chain(info).filter(|s| !s.is_empty());
    parts.map(|s| normalize(s).replace('\n', " ")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comic_info() {
        let xml = "\u{feff}<?xml version=\"1.0\"?><ComicInfo><Title> 第1話 </Title><Series>S &amp; T</Series>
            <Writer>A</Writer><Penciller>A</Penciller><Genre>g1, g2</Genre><Tags>t</Tags></ComicInfo>";
        let want = Info {
            title: "第1話".into(),
            series: "S & T".into(),
            author: "A".into(),
            tags: "t, g1, g2".into(),
        };
        assert_eq!(info(xml.as_bytes()), want);
        assert_eq!(info(b"<broken"), Info::default());
    }
}
