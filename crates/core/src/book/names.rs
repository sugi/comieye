use std::{cmp::Ordering, iter::Peekable, str::Chars};

const IMAGE_EXTENSIONS: [&str; 9] = ["jpg", "jpeg", "jpe", "png", "webp", "gif", "bmp", "avif", "jxl"];

/// Formats that cannot be decoded are listed too, so that they show an error instead of silently missing.
pub fn is_page_name(name: &str) -> bool {
    let mut parts = name.split(['/', '\\']);
    let file = parts.next_back().unwrap_or("");
    let hidden = file.starts_with('.') || parts.any(|p| p == "__MACOSX");
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    !hidden && IMAGE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

/// Compares folder by folder, with runs of digits compared as numbers.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.split(['/', '\\']), b.split(['/', '\\']));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) => match part_cmp(p, q) {
                Ordering::Equal => {}
                o => return o,
            },
        }
    }
}

fn part_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let o = match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let (p, q) = (number(&mut a), number(&mut b));
                p.len().cmp(&q.len()).then(p.cmp(&q))
            }
            (Some(p), Some(q)) => {
                a.next();
                b.next();
                p.to_lowercase().cmp(q.to_lowercase())
            }
        };
        if o != Ordering::Equal {
            return o;
        }
    }
}

/// Without leading zeros, so that a longer result is a larger number.
fn number(c: &mut Peekable<Chars>) -> String {
    let mut s = String::new();
    while let Some(d) = c.next_if(char::is_ascii_digit) {
        if d != '0' || !s.is_empty() {
            s.push(d);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value_and_folders_stay_together() {
        let sorted =
            ["1.jpg", "2.jpg", "010.jpg", "10b.jpg", "a/9.png", "a/10.png", "a b/1.png", "B/1.png", "c.png"];
        let mut v = sorted;
        v.reverse();
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, sorted);
        assert_eq!(natural_cmp("第2巻", "第10巻"), Ordering::Less);
        assert_eq!(natural_cmp("99999999999999999999998", "99999999999999999999999"), Ordering::Less);
        assert_ne!(natural_cmp("01.jpg", "1.jpg"), Ordering::Equal);
    }

    #[test]
    fn page_names() {
        for n in ["1.jpg", "a/b.PNG", "x.webp", "a\\b.jpeg"] {
            assert!(is_page_name(n), "{n}");
        }
        for n in ["a.txt", "jpg", "__MACOSX/a/1.jpg", "a/._1.jpg", "a/", "ComicInfo.xml"] {
            assert!(!is_page_name(n), "{n}");
        }
    }
}
