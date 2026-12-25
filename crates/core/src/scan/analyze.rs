use std::{fs::File, io::Read, os::unix::fs::FileExt, path::Path};

use unicode_normalization::UnicodeNormalization;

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

/// The form in which text is compared: full and half width, and upper and lower case, are the same.
pub fn normalize(s: &str) -> String {
    s.nfkc().flat_map(char::to_lowercase).nfkc().collect()
}

pub fn search_text(folder: &str, name: &str, info: [&str; 4]) -> String {
    let path = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
    let parts = std::iter::once(path.as_str()).chain(info).filter(|s| !s.is_empty());
    parts.map(|s| normalize(s).replace('\n', " ")).collect::<Vec<_>>().join("\n")
}

/// Text that sorts in natural order when compared byte by byte: a number starts with its length.
/// The library stores it, so a change here needs an upgrade of the stored keys.
pub fn sort_key(name: &str) -> String {
    let text = normalize(name);
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text.as_str();
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let end = rest[start..].find(|c: char| !c.is_ascii_digit()).map_or(rest.len(), |n| start + n);
        out.push_str(&rest[..start]);
        push_number(&mut out, rest[start..end].trim_start_matches('0'));
        rest = &rest[end..];
    }
    out + rest
}

fn push_number(out: &mut String, digits: &str) {
    if digits.len() < 10 {
        out.push(char::from(b'0' + digits.len() as u8));
    } else {
        // Comes after every number of nine digits, because `:` follows `9`. The length is a number too.
        out.push_str("9:");
        push_number(out, &digits.len().to_string());
    }
    out.push_str(digits);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_keys_give_natural_order() {
        let v = ["1巻", "２巻", "9巻", "010巻", "10巻 b", "100", "a1", "A 2", "b"];
        let mut keys: Vec<_> = v.iter().map(|s| sort_key(s)).collect();
        assert!(keys[..5].is_sorted(), "{keys:?}");
        keys.sort();
        assert!(sort_key("vol 2") < sort_key("Vol 10") && sort_key("vol 0") < sort_key("vol 1"));
    }

    #[test]
    fn numbers_of_any_length_sort_by_value() {
        let (long, longer) = ("9".repeat(99), "1".repeat(100));
        let numbers = ["7", "99", "999999999", "1000000000", "1000000001", "123456789012", &long, &longer];
        for (small, large) in numbers.iter().zip(&numbers[1..]) {
            assert!(sort_key(small) < sort_key(large), "{small} {large}");
            assert!(
                sort_key(&format!("a {small}~")) < sort_key(&format!("a 00{large} b")),
                "{small} {large}"
            );
        }
        // Between the same characters as a short number.
        assert!(sort_key("/") < sort_key("1000000000") && sort_key("1000000000") < sort_key(":"));
    }

    #[test]
    fn keys_of_short_numbers_stay_as_they_are_stored() {
        assert_eq!(sort_key("Vol 007 (999999999) 0"), "vol 17 (9999999999) 0");
    }

    #[test]
    fn full_and_half_width_are_the_same() {
        assert_eq!(normalize("ＡＢＣ　ｶﾞ１"), "abc ガ1");
        assert_eq!(normalize("ガ"), normalize("か\u{3099}".replace('か', "カ").as_str()));
    }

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
