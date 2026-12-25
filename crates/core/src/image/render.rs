use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image};

use super::{Fit, Layout, Levels, Manual, Pixels, Placed, View, adjust, layout};
use crate::{
    Error, Result,
    book::{Book, PageSize},
    error::Cancel,
};

#[derive(Clone, Copy, Debug)]
pub struct RenderSpec {
    pub view: View,
    /// The first page of a pair goes on the right.
    pub rtl: bool,
    pub quality: u8,
    /// Below 1, the image has fewer pixels than its place on screen.
    pub scale: f32,
    /// Quarter turns to the right, for all pages shown together.
    pub turns: u8,
}

pub struct Rendered {
    /// Places on screen, also when `RenderSpec::scale` made the image smaller.
    pub layout: Layout,
    /// For each entry of `layout.pages`: the page number, and the error shown in its place.
    pub pages: Vec<(usize, Option<String>)>,
    pub jpeg: Vec<u8>,
}

pub fn resize(px: Pixels, w: u32, h: u32) -> Result<Pixels> {
    if (px.w, px.h) == (w, h) {
        return Ok(px);
    }
    let ty = if px.channels == 1 { PixelType::U8 } else { PixelType::U8x3 };
    let src = Image::from_vec_u8(px.w, px.h, px.data, ty).map_err(Error::broken)?;
    let mut dst = Image::new(w, h, ty);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    Resizer::new().resize(&src, &mut dst, &options).map_err(Error::broken)?;
    Ok(Pixels { w, h, channels: px.channels, data: dst.into_vec() })
}

pub fn encode(px: &Pixels, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(px.data.len() / 4);
    let ty = if px.channels == 1 { jpeg_encoder::ColorType::Luma } else { jpeg_encoder::ColorType::Rgb };
    let (w, h) = (px.w.try_into().map_err(Error::broken)?, px.h.try_into().map_err(Error::broken)?);
    jpeg_encoder::Encoder::new(&mut out, quality).encode(&px.data, w, h, ty).map_err(Error::broken)?;
    Ok(out)
}

/// Draws the pages shown together as one image. A broken page leaves its place black and reports its error.
/// `correction` gives the brightness of one page from its pixels at screen size.
pub fn render_unit(
    book: &Book,
    unit: &[usize],
    sizes: &[PageSize],
    spec: &RenderSpec,
    correction: &(dyn Fn(usize, &Pixels) -> (Levels, Manual) + Sync),
    cancel: &Cancel,
) -> Result<Rendered> {
    let mut order: Vec<usize> = unit.to_vec();
    if spec.rtl {
        order.reverse();
    }
    let page_sizes: Vec<PageSize> = order.iter().map(|&p| sizes[p]).collect();
    let upright = layout(&page_sizes, before_turning(spec.view, spec.turns));
    let image = upright.scaled(spec.scale);
    let draw = |i: usize| -> Result<Pixels> {
        let (page, at) = (order[i], image.pages[i]);
        let px = book.pixels(page, (at.w, at.h), cancel)?;
        cancel.check()?;
        let mut px = resize(px, at.w, at.h)?;
        let (levels, manual) = correction(page, &px);
        adjust(&mut px, levels, manual);
        cancel.check()?;
        Ok(px)
    };
    let mut drawn: Vec<Result<Pixels>> = std::thread::scope(|s| {
        let draw = &draw;
        let others: Vec<_> = (1..order.len()).map(|i| s.spawn(move || draw(i))).collect();
        let first = draw(0);
        let lost = |_| Err(Error::Broken("the page could not be drawn".into()));
        std::iter::once(first).chain(others.into_iter().map(|t| t.join().unwrap_or_else(lost))).collect()
    });
    cancel.check()?;
    let pages = order.iter().zip(&drawn).map(|(&p, d)| (p, d.as_ref().err().map(Error::to_string))).collect();
    let px = match &mut drawn[..] {
        [Ok(only)] => std::mem::replace(only, Pixels { w: 0, h: 0, channels: 1, data: vec![] }),
        all => join(&image, all),
    };
    let jpeg = encode(&turn(px, spec.turns), spec.quality)?;
    Ok(Rendered { jpeg, layout: turned(upright, spec.turns), pages })
}

/// The window as an upright page has to fill it, so that the page fits once it is turned.
fn before_turning(view: View, turns: u8) -> View {
    if turns.is_multiple_of(2) {
        return view;
    }
    let fit = match view.fit {
        Fit::Width => Fit::Height,
        Fit::Height => Fit::Width,
        other => other,
    };
    View { w: view.h, h: view.w, fit, ..view }
}

fn turned(layout: Layout, turns: u8) -> Layout {
    (0..turns % 4).fold(layout, |l, _| {
        let place = |p: &Placed| Placed { x: l.h - p.y - p.h, y: p.x, w: p.h, h: p.w };
        Layout { w: l.h, h: l.w, pages: l.pages.iter().map(place).collect() }
    })
}

fn turn(px: Pixels, turns: u8) -> Pixels {
    let (w, h, n) = (px.w as usize, px.h as usize, px.channels);
    let from: Box<dyn Fn(usize, usize) -> usize> = match turns % 4 {
        0 => return px,
        1 => Box::new(|x, y| (h - 1 - x) * w + y),
        2 => Box::new(|x, y| (h - 1 - y) * w + w - 1 - x),
        _ => Box::new(|x, y| x * w + w - 1 - y),
    };
    let (to_w, to_h) = if turns.is_multiple_of(2) { (w, h) } else { (h, w) };
    let mut data = Vec::with_capacity(px.data.len());
    for y in 0..to_h {
        for x in 0..to_w {
            data.extend_from_slice(&px.data[from(x, y) * n..][..n]);
        }
    }
    Pixels { w: to_w as u32, h: to_h as u32, channels: n, data }
}

fn join(layout: &Layout, pages: &[Result<Pixels>]) -> Pixels {
    let channels = pages.iter().flatten().map(|p| p.channels).max().unwrap_or(1);
    let row = layout.w as usize * channels;
    let mut data = vec![0; row * layout.h as usize];
    for (at, px) in layout.pages.iter().zip(pages) {
        let Ok(px) = px else { continue };
        let from = px.data.chunks_exact(px.w as usize * px.channels);
        for (src, dst) in from.zip(data.chunks_exact_mut(row).skip(at.y as usize)) {
            let dst = &mut dst[at.x as usize * channels..][..px.w as usize * channels];
            if px.channels == channels {
                dst.copy_from_slice(src);
            } else {
                dst.as_chunks_mut::<3>().0.iter_mut().zip(src).for_each(|(d, v)| d.fill(*v));
            }
        }
    }
    Pixels { w: layout.w, h: layout.h, channels, data }
}
