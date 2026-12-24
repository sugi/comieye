//! Size on screen for one page, or for two pages treated as one image.

use crate::book::PageSize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    Width,
    Height,
    #[default]
    Both,
    Original,
}

impl std::str::FromStr for Fit {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        Ok(match s {
            "width" => Self::Width,
            "height" => Self::Height,
            "both" => Self::Both,
            "original" => Self::Original,
            _ => return Err("use width, height, both or original".into()),
        })
    }
}

/// The window in screen pixels and how pages fill it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub w: u32,
    pub h: u32,
    pub fit: Fit,
    pub allow_upscale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub w: u32,
    pub h: u32,
    /// In the order of the given sizes, from left to right.
    pub pages: Vec<Placed>,
}

impl Layout {
    pub fn scaled(&self, by: f32) -> Self {
        let at = |v: u32| (v as f64 * by as f64).round() as u32;
        let place = |p: &Placed| {
            let (x, y) = (at(p.x), at(p.y));
            Placed { x, y, w: (at(p.x + p.w) - x).max(1), h: (at(p.y + p.h) - y).max(1) }
        };
        let pages: Vec<Placed> = self.pages.iter().map(place).collect();
        let end = |f: fn(&Placed) -> u32| pages.iter().map(f).max().unwrap_or(1);
        Self { w: end(|p| p.x + p.w), h: end(|p| p.y + p.h), pages }
    }
}

/// Larger images cannot be drawn by common graphics chips.
const MAX_SIDE: f64 = 16384.0;
const MAX_AREA: f64 = 100_000_000.0;
/// Stands in for a page whose size cannot be read.
const UNKNOWN: (f64, f64) = (1000.0, 1500.0);

pub fn layout(left_to_right: &[PageSize], view: View) -> Layout {
    let natural: Vec<(f64, f64, bool)> = left_to_right
        .iter()
        .map(|s| match *s {
            PageSize::Pixels { w, h } => (w as f64, h as f64, false),
            PageSize::Scalable { w, h } => (w as f64, h as f64, true),
            PageSize::Broken => (UNKNOWN.0, UNKNOWN.1, true),
        })
        .collect();
    let mut sizes: Vec<(f64, f64)> = if view.fit == Fit::Original {
        natural.iter().map(|&(w, h, _)| (w, h)).collect()
    } else {
        // Pages of a spread get the same height. Without upscaling, the smallest page sets the limit.
        let aspect: f64 = natural.iter().map(|(w, h, _)| w / h).sum();
        let (by_width, by_height) = (view.w as f64 / aspect, view.h as f64);
        let mut height = match view.fit {
            Fit::Width => by_width,
            Fit::Height => by_height,
            _ => by_width.min(by_height),
        };
        if !view.allow_upscale {
            let fixed = natural.iter().filter(|p| !p.2).map(|p| p.1);
            height = fixed.fold(height, f64::min);
        }
        natural.iter().map(|(w, h, _)| (w / h * height, height)).collect()
    };
    let (w, h) = (sizes.iter().map(|s| s.0).sum::<f64>(), sizes.iter().map(|s| s.1).fold(0.0, f64::max));
    let shrink = (MAX_SIDE / w).min(MAX_SIDE / h).min((MAX_AREA / (w * h)).sqrt());
    if shrink < 1.0 {
        sizes.iter_mut().for_each(|s| *s = (s.0 * shrink, s.1 * shrink));
    }

    let h = sizes.iter().map(|s| s.1).fold(0.0, f64::max).round().max(1.0) as u32;
    let mut x = 0.0;
    let mut pages = Vec::new();
    for (pw, ph) in sizes {
        // Rounding the edges instead of the widths keeps the total within the window.
        let (left, right) = (f64::round(x) as u32, f64::round(x + pw) as u32);
        let ph = (ph.round() as u32).max(1);
        pages.push(Placed { x: left, y: (h - ph) / 2, w: (right - left).max(1), h: ph });
        x += pw;
    }
    Layout { w: pages.last().map_or(1, |p| p.x + p.w), h, pages }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: PageSize = PageSize::Pixels { w: 1000, h: 1500 };

    fn size(pages: &[PageSize], w: u32, h: u32, fit: Fit, allow_upscale: bool) -> (u32, u32) {
        let l = layout(pages, View { w, h, fit, allow_upscale });
        (l.w, l.h)
    }

    #[test]
    fn a_page_larger_than_the_window() {
        for up in [false, true] {
            assert_eq!(size(&[PAGE], 800, 600, Fit::Width, up), (800, 1200));
            assert_eq!(size(&[PAGE], 800, 600, Fit::Height, up), (400, 600));
            assert_eq!(size(&[PAGE], 800, 600, Fit::Both, up), (400, 600));
            assert_eq!(size(&[PAGE], 800, 600, Fit::Original, up), (1000, 1500));
        }
    }

    #[test]
    fn a_page_smaller_than_the_window_grows_only_when_allowed() {
        for (fit, grown) in [
            (Fit::Width, (4000, 6000)),
            (Fit::Height, (2000, 3000)),
            (Fit::Both, (2000, 3000)),
            (Fit::Original, (1000, 1500)),
        ] {
            assert_eq!(size(&[PAGE], 4000, 3000, fit, true), grown);
            assert_eq!(size(&[PAGE], 4000, 3000, fit, false), (1000, 1500));
        }
    }

    #[test]
    fn a_spread_is_one_image_without_a_gap() {
        let l = layout(&[PAGE, PAGE], View { w: 1001, h: 9999, fit: Fit::Both, allow_upscale: false });
        assert_eq!((l.w, l.h), (1001, 751));
        assert_eq!(l.pages[0].x + l.pages[0].w, l.pages[1].x);
        assert_eq!(size(&[PAGE, PAGE], 9999, 750, Fit::Height, false), (1000, 750));
        assert_eq!(size(&[PAGE, PAGE], 100, 100, Fit::Original, false), (2000, 1500));
    }

    #[test]
    fn pages_of_a_spread_get_the_same_height() {
        let small = PageSize::Pixels { w: 500, h: 750 };
        let l = layout(&[PAGE, small], View { w: 9999, h: 9999, fit: Fit::Both, allow_upscale: false });
        assert_eq!((l.w, l.h), (1000, 750));
        let l = layout(&[PAGE, small], View { w: 9999, h: 9999, fit: Fit::Original, allow_upscale: false });
        assert_eq!((l.w, l.h, l.pages[1].y), (1500, 1500, 375));
    }

    #[test]
    fn drawn_pages_always_fill_the_window() {
        let text = PageSize::Scalable { w: 1000, h: 1500 };
        assert_eq!(size(&[text], 4000, 3000, Fit::Both, false), (2000, 3000));
        assert_eq!(size(&[PageSize::Broken], 4000, 3000, Fit::Both, false), (2000, 3000));
    }

    #[test]
    fn extreme_shapes_stay_drawable() {
        let strip = PageSize::Pixels { w: 800, h: 40_000 };
        let (w, h) = size(&[strip], 2160, 3840, Fit::Width, true);
        assert!(h <= 16384 && w > 300, "{w}x{h}");
        assert_eq!(size(&[PageSize::Pixels { w: 60_000, h: 1 }], 100, 100, Fit::Both, false), (100, 1));
    }
}
