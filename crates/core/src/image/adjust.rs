use super::Pixels;

/// Input values that become black and white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    pub black: f32,
    pub white: f32,
}

impl Levels {
    pub const NONE: Self = Self { black: 0.0, white: 255.0 };
    /// Used until the levels of a book are measured. It costs the same per page as measured ones.
    pub const FIXED: Self = Self { black: 20.0, white: 235.0 };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manual {
    pub gamma: f32,
}

impl Default for Manual {
    fn default() -> Self {
        Self { gamma: 1.0 }
    }
}

pub fn adjust(px: &mut Pixels, levels: Levels, manual: Manual) {
    if levels == Levels::NONE && manual == Manual::default() {
        return;
    }
    let range = (levels.white - levels.black).max(1.0);
    let table: [u8; 256] = std::array::from_fn(|i| {
        let v = ((i as f32 - levels.black) / range).clamp(0.0, 1.0);
        (v.powf(1.0 / manual.gamma) * 255.0).round() as u8
    });
    for v in &mut px.data {
        *v = table[*v as usize];
    }
}
