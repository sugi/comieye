use serde::{Deserialize, Serialize};

use super::Pixels;
use crate::levels::luma;

/// The values of ink and paper.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Levels {
    pub black: f32,
    pub white: f32,
}

impl Levels {
    pub const NONE: Self = Self { black: 0.0, white: 255.0 };
}

/// What is done after measuring. Every factor leaves the page as it is at 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manual {
    /// Values that ink and paper get. No pixel is darker or brighter before the other values apply.
    pub target: Levels,
    /// Above 1 is brighter.
    pub gamma: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub sharpness: f32,
}

impl Default for Manual {
    fn default() -> Self {
        Self {
            target: Levels::NONE,
            gamma: 1.0,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            sharpness: 1.0,
        }
    }
}

/// `levels` are the values of ink and paper in `px`.
pub fn adjust(px: &mut Pixels, levels: Levels, manual: Manual) {
    let table = table(levels, manual);
    if table.iter().enumerate().any(|(i, &v)| i != v as usize) {
        px.data.iter_mut().for_each(|v| *v = table[*v as usize]);
    }
    if manual.saturation != 1.0 && px.channels == 3 {
        saturate(px, manual.saturation);
    }
    if manual.sharpness != 1.0 {
        sharpen(px, manual.sharpness);
    }
}

fn table(from: Levels, manual: Manual) -> [u8; 256] {
    let to = manual.target;
    let range = (from.white - from.black).max(1.0);
    std::array::from_fn(|i| {
        let v = ((i as f32 - from.black) / range).clamp(0.0, 1.0);
        let v = (to.black + v * (to.white - to.black)) / 255.0;
        let v = v.powf(1.0 / manual.gamma) * manual.brightness;
        (((v - 0.5) * manual.contrast + 0.5) * 255.0).round() as u8
    })
}

/// `from` at 0, `to` at 1, and beyond `to` above 1.
fn blend(from: u8, to: u8, amount: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * amount).round() as u8
}

fn saturate(px: &mut Pixels, amount: f32) {
    for p in px.data.as_chunks_mut::<3>().0 {
        let grey = luma(p);
        p.iter_mut().for_each(|v| *v = blend(grey, *v, amount));
    }
}

/// Moves each pixel away from the average of its neighbourhood, or towards it below 1.
fn sharpen(px: &mut Pixels, amount: f32) {
    let (n, row) = (px.channels, px.w as usize * px.channels);
    if px.w < 3 || px.h < 3 {
        return;
    }
    let old = px.data.clone();
    for y in 1..px.h as usize - 1 {
        let [above, here, below] = [y - 1, y, y + 1].map(|y| &old[y * row..][..row]);
        for (x, out) in px.data[y * row..][..row].iter_mut().enumerate().take(row - n).skip(n) {
            let sum = |r: &[u8]| r[x - n] as u32 + r[x] as u32 + r[x + n] as u32;
            // The centre counts five times.
            let smooth = (sum(above) + sum(here) + sum(below) + here[x] as u32 * 4 + 6) / 13;
            *out = blend(smooth as u8, here[x], amount);
        }
    }
}
