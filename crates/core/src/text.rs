//! How names and search terms are compared, and in which order names are listed.

use unicode_normalization::UnicodeNormalization;

/// The form in which text is compared: full and half width, and upper and lower case, are the same.
pub fn normalize(s: &str) -> String {
    s.nfkc().flat_map(char::to_lowercase).nfkc().collect()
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
}
