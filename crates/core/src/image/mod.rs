//! From page bytes to the JPEG that a UI shows.

mod adjust;
mod decode;
mod layout;
mod render;

pub use adjust::{Levels, Manual, adjust};
pub use decode::{MAX_PIXELS, decode, size};
pub(crate) use decode::{check_size, is_coloured, without_unused_colour};
pub use layout::{Fit, Layout, Placed, View, layout};
pub use render::{RenderSpec, Rendered, encode, render_unit, resize};

/// Rows of 8-bit samples without padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    /// 1 for grey, 3 for RGB.
    pub channels: usize,
    pub data: Vec<u8>,
}
