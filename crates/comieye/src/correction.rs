//! Brightness of the pages of one stream.

use comieye_core::{
    image::{Levels, Manual, Pixels},
    settings::Enhance,
};

pub struct Correction {
    enhance: Enhance,
}

impl Correction {
    pub fn new(enhance: Enhance) -> Self {
        Self { enhance }
    }

    /// `px` is the page at its size on screen.
    pub fn for_page(&self, _page: usize, _px: &Pixels) -> (Levels, Manual) {
        let e = &self.enhance;
        if !e.enabled {
            return (Levels::NONE, Manual::default());
        }
        (if e.auto_level { Levels::FIXED } else { Levels::NONE }, Manual { gamma: e.gamma })
    }
}
