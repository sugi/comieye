use crate::text::sort_key;

const IMAGE_EXTENSIONS: [&str; 9] = ["jpg", "jpeg", "jpe", "png", "webp", "gif", "bmp", "avif", "jxl"];

/// Formats that cannot be decoded are listed too, so that they show an error instead of silently missing.
pub fn is_page_name(name: &str) -> bool {
    let mut parts = name.split(['/', '\\']);
    let file = parts.next_back().unwrap_or("");
    let hidden = file.starts_with('.') || parts.any(|p| p == "__MACOSX");
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    !hidden && IMAGE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

/// Sorts folder by folder in the order of the library. Names that are alike in it follow by their text.
pub fn natural_key(name: &str) -> (Vec<String>, String) {
    (name.split(['/', '\\']).map(sort_key).collect(), name.into())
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
        v.sort_by_key(|n| natural_key(n));
        assert_eq!(v, sorted);
        assert!(natural_key("第2巻") < natural_key("第10巻"));
        assert!(natural_key("99999999999999999999998") < natural_key("99999999999999999999999"));
        assert_ne!(natural_key("01.jpg"), natural_key("1.jpg"));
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
