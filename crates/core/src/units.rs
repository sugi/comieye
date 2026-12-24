//! Which pages are shown together. Every UI moves through this list, with or without spreads.

use crate::book::PageSize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pairing {
    pub spread: bool,
    /// Moves the pairing by one page, for books whose spreads are off by one.
    pub shift: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Units {
    /// Pages in reading order. The first page of a pair is on the right in a right-to-left book.
    pub list: Vec<Vec<usize>>,
    /// False while the sizes of later pages are unknown. The list so far does not change.
    pub complete: bool,
}

fn is_wide(s: PageSize) -> bool {
    matches!(s, PageSize::Pixels { w, h } | PageSize::Scalable { w, h } if w > h)
}

/// `sizes` may cover only the first pages of a book with `count` pages.
pub fn units(sizes: &[PageSize], count: usize, pairing: Pairing) -> Units {
    if !pairing.spread {
        return Units { list: (0..count).map(|p| vec![p]).collect(), complete: true };
    }
    let mut list = Vec::new();
    let mut page = 0;
    while page < count {
        let first_alone = page == 0 || (pairing.shift && page == 1) || page + 1 == count;
        let alone = first_alone
            || match sizes.get(page..page + 2) {
                Some(s) => is_wide(s[0]) || is_wide(s[1]),
                None if sizes.get(page).is_some_and(|s| is_wide(*s)) => true,
                None => return Units { list, complete: false },
            };
        list.push(if alone { vec![page] } else { vec![page, page + 1] });
        page += list.last().map_or(1, Vec::len);
    }
    Units { list, complete: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALL: PageSize = PageSize::Pixels { w: 2, h: 3 };
    const WIDE: PageSize = PageSize::Pixels { w: 3, h: 2 };

    fn spreads(sizes: &[PageSize], shift: bool) -> Vec<Vec<usize>> {
        let u = units(sizes, sizes.len(), Pairing { spread: true, shift });
        assert!(u.complete);
        u.list
    }

    #[test]
    fn single_pages_need_no_sizes() {
        let u = units(&[], 3, Pairing::default());
        assert_eq!(u, Units { list: vec![vec![0], vec![1], vec![2]], complete: true });
    }

    #[test]
    fn cover_and_last_page_without_a_partner_are_alone() {
        assert_eq!(spreads(&[TALL; 5], false), [vec![0], vec![1, 2], vec![3, 4]]);
        assert_eq!(spreads(&[TALL; 4], false), [vec![0], vec![1, 2], vec![3]]);
        assert_eq!(spreads(&[TALL; 1], false), [vec![0]]);
        assert_eq!(spreads(&[], false), Vec::<Vec<usize>>::new());
    }

    #[test]
    fn shift_moves_the_pairs_by_one() {
        assert_eq!(spreads(&[TALL; 5], true), [vec![0], vec![1], vec![2, 3], vec![4]]);
        assert_eq!(spreads(&[TALL; 1], true), [vec![0]]);
    }

    #[test]
    fn wide_pages_are_alone_and_pairing_starts_again_after_them() {
        let s = [TALL, TALL, WIDE, TALL, TALL, TALL];
        assert_eq!(spreads(&s, false), [vec![0], vec![1], vec![2], vec![3, 4], vec![5]]);
        assert_eq!(spreads(&[WIDE, WIDE, TALL, TALL], false), [vec![0], vec![1], vec![2, 3]]);
    }

    #[test]
    fn broken_pages_pair_like_others() {
        assert_eq!(spreads(&[TALL, PageSize::Broken, TALL], false), [vec![0], vec![1, 2]]);
    }

    #[test]
    fn a_partial_list_is_the_start_of_the_full_one() {
        let s = [TALL, TALL, TALL, WIDE, TALL, TALL, WIDE, TALL, TALL];
        for shift in [false, true] {
            let full = spreads(&s, shift);
            for known in 0..s.len() {
                let u = units(&s[..known], s.len(), Pairing { spread: true, shift });
                assert!(full.starts_with(&u.list), "{known} known, shift {shift}");
                assert!(u.list.iter().flatten().count() + 2 >= known);
            }
        }
    }
}
