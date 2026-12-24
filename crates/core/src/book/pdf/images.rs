//! Finds pages that show one image and nothing else.

use std::collections::HashMap;

use super::objects::{Dict, Lexer, Object, Objects, Stream};
use crate::error::Cancel;

const MAX_CONTENT: u64 = 4 << 20;
const MAX_STATES: usize = 256;
/// How many images and sets of parameters are read for one page. Each can be large, and a page can name them often.
const MAX_LOOKUPS: usize = 64;
/// How far the image may be off the edge of the page, as a part of the page.
const EDGE: f64 = 0.005;
/// How much the shape of a pixel may differ from a square.
const STRETCH: f64 = 0.01;

pub struct PageImage {
    pub w: u32,
    pub h: u32,
    pub kind: Kind,
    pub stream: Stream,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Plain grey or RGB, with this many channels.
    Jpeg(usize),
    /// Rows of 8-bit samples of grey or RGB, with this many channels.
    Samples(usize),
    /// Only PDFium knows how to show it.
    Special,
}

#[derive(Clone, Copy)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn new(v: &[f64]) -> Option<Self> {
        let [a, b, c, d] = *v else { return None };
        Some(Self { x0: a.min(c), y0: b.min(d), x1: a.max(c), y1: b.max(d) })
    }

    fn size(&self) -> (f64, f64) {
        (self.x1 - self.x0, self.y1 - self.y0)
    }

    /// How far the edges are inside of `page`, as a part of its size.
    fn inside(&self, page: &Rect) -> [f64; 4] {
        let (w, h) = page.size();
        [(self.x0 - page.x0) / w, (self.y0 - page.y0) / h, (page.x1 - self.x1) / w, (page.y1 - self.y1) / h]
    }

    fn covers(&self, page: &Rect) -> bool {
        self.inside(page).iter().all(|d| *d <= EDGE)
    }

    fn matches(&self, page: &Rect) -> bool {
        self.inside(page).iter().all(|d| d.abs() <= EDGE)
    }
}

#[derive(Clone)]
struct State {
    matrix: [f64; 6],
    text_mode: f64,
    /// No clipping, transparency or other effect that changes an image.
    plain: bool,
}

impl State {
    fn transform(&mut self, m: [f64; 6]) {
        let [a, b, c, d, e, f] = self.matrix;
        self.matrix = [
            m[0] * a + m[1] * c,
            m[0] * b + m[1] * d,
            m[2] * a + m[3] * c,
            m[2] * b + m[3] * d,
            m[4] * a + m[5] * c + e,
            m[4] * b + m[5] * d + f,
        ];
    }

    /// Where a rectangle ends up, unless it is turned.
    fn place(&self, x: f64, y: f64, w: f64, h: f64) -> Option<Rect> {
        let [a, b, c, d, e, f] = self.matrix;
        let level = b.abs() < a.abs() * 1e-4 && c.abs() < d.abs() * 1e-4;
        if level { Rect::new(&[a * x + e, d * y + f, a * (x + w) + e, d * (y + h) + f]) } else { None }
    }

    /// Whether an image drawn now is the page, neither turned nor mirrored.
    fn fills(&self, page: &Rect) -> bool {
        let upright = self.matrix[0] > 0.0 && self.matrix[3] > 0.0;
        self.plain && upright && self.place(0.0, 0.0, 1.0, 1.0).is_some_and(|r| r.matches(page))
    }
}

/// The parts of the current path that matter for clipping.
#[derive(Clone, Copy, PartialEq)]
enum Path {
    Empty,
    /// One rectangle around the whole page.
    Page,
    Other,
}

/// `None` when the page shows anything else, or cannot be understood for sure.
pub fn page_image(objects: &Objects, page: &Dict, cancel: &Cancel) -> Option<PageImage> {
    let turned = match objects.entry(page, "Rotate")? {
        Object::Null => 0.0,
        o => o.number()?,
    };
    if turned % 360.0 != 0.0 || !only_links(objects, page)? {
        return None;
    }
    let bounds = bounds(objects, page)?;
    let resources = objects.dict(page, "Resources")?;
    let content = content(objects, page)?;
    let image = last_image(objects, &content, &resources, &bounds, cancel)?;
    let (w, h) = bounds.size();
    let stretch = (image.w as f64 / image.h as f64) / (w / h) - 1.0;
    (stretch.abs() <= STRETCH).then_some(image)
}

/// Links are not drawn. Other notes are drawn on top of the page.
fn only_links(objects: &Objects, page: &Dict) -> Option<bool> {
    let notes = match objects.entry(page, "Annots")? {
        Object::Null => return Some(true),
        Object::Array(a) => a,
        _ => return None,
    };
    for n in notes.iter() {
        let Object::Dict(n) = objects.resolve(n)? else { return None };
        if !matches!(objects.entry(&n, "Subtype")?.name(), Some("Link" | "Popup")) || n.contains_key("AP") {
            return Some(false);
        }
    }
    Some(true)
}

fn bounds(objects: &Objects, page: &Dict) -> Option<Rect> {
    let media = Rect::new(&objects.numbers(page, "MediaBox")?)?;
    let shown = match objects.entry(page, "CropBox")? {
        Object::Null => media,
        _ => {
            let crop = Rect::new(&objects.numbers(page, "CropBox")?)?;
            Rect {
                x0: media.x0.max(crop.x0),
                y0: media.y0.max(crop.y0),
                x1: media.x1.min(crop.x1),
                y1: media.y1.min(crop.y1),
            }
        }
    };
    let (w, h) = shown.size();
    (w > 0.0 && h > 0.0).then_some(shown)
}

/// The drawing operators.
fn content(objects: &Objects, page: &Dict) -> Option<Vec<u8>> {
    let parts = match objects.entry(page, "Contents")? {
        Object::Array(a) => a,
        _ => vec![page.get("Contents")?.clone()],
    };
    let mut content = Vec::new();
    for p in &parts {
        let data = objects.unpack(&objects.stream(p)?, MAX_CONTENT)?;
        if data.filter.is_some() {
            return None;
        }
        content.extend(data.bytes);
        content.push(b'\n');
        if content.len() as u64 > MAX_CONTENT {
            return None;
        }
    }
    Some(content)
}

/// Follows the drawing operators. What is drawn before an image that fills the page does not matter, because it is
/// covered. Anything drawn after it does.
fn last_image(
    objects: &Objects,
    content: &[u8],
    resources: &Dict,
    page: &Rect,
    cancel: &Cancel,
) -> Option<PageImage> {
    let mut l = Lexer::new(content);
    let mut state = State { matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], text_mode: 0.0, plain: true };
    let mut saved: Vec<State> = Vec::new();
    let (mut path, mut clip) = (Path::Empty, false);
    let mut found: Option<PageImage> = None;
    let mut operands: Vec<Object> = Vec::new();
    let mut harmless: HashMap<String, bool> = HashMap::new();
    let mut lookups = 0;
    let mut look_up = || {
        lookups += 1;
        (lookups <= MAX_LOOKUPS && !cancel.is_cancelled()).then_some(())
    };
    while !l.at_end() {
        let word = match l.next()? {
            Object::Word(w) => w,
            o => {
                operands.push(o);
                continue;
            }
        };
        let numbers = || operands.iter().map(Object::number).collect::<Option<Vec<f64>>>();
        match word.as_str() {
            "q" if saved.len() == MAX_STATES => return None,
            "q" => saved.push(state.clone()),
            "Q" => state = saved.pop()?,
            "cm" => state.transform(numbers()?.try_into().ok()?),
            "gs" => {
                let name = operands.first()?.name()?;
                if !harmless.contains_key(name) {
                    look_up()?;
                    harmless.insert(name.into(), changes_nothing(objects, resources, name)?);
                }
                state.plain &= harmless[name];
            }

            "re" => {
                let [x, y, w, h] = numbers()?[..] else { return None };
                let around = state.place(x, y, w, h).is_some_and(|r| r.covers(page));
                path = if path == Path::Empty && around { Path::Page } else { Path::Other };
            }
            "m" | "l" | "c" | "v" | "y" | "h" => path = Path::Other,
            "W" | "W*" => clip = true,
            "n" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                if word != "n" && found.is_some() {
                    return None;
                }
                state.plain &= !clip || path == Path::Page;
                (path, clip) = (Path::Empty, false);
            }
            "sh" if found.is_some() => return None,

            "Do" => {
                look_up()?;
                let images = objects.dict(resources, "XObject")?;
                let stream = objects.stream(images.get(operands.first()?.name()?)?)?;
                let image = match objects.entry(&stream.dict, "Subtype")?.name()? {
                    "Image" if state.fills(page) => opaque(objects, stream, resources),
                    _ => None,
                };
                if image.is_none() && found.is_some() {
                    return None;
                }
                found = image;
            }

            "Tr" => state.text_mode = operands.first()?.number()?,
            "Tj" | "TJ" | "'" | "\"" => match state.text_mode {
                // Invisible, as in the text layer of scanned books.
                3.0 => {}
                _ if found.is_some() => return None,
                m => state.plain &= m < 4.0,
            },
            // The content can belong to a layer that is switched off.
            "BDC" if operands.first()?.name() == Some("OC") => return None,

            "BT" | "ET" | "Tf" | "Td" | "TD" | "Tm" | "T*" | "Tc" | "Tw" | "Tz" | "TL" | "Ts" => {}
            "w" | "J" | "j" | "M" | "d" | "ri" | "i" | "sh" | "BDC" | "BMC" | "EMC" | "MP" | "DP" => {}
            "g" | "G" | "rg" | "RG" | "k" | "K" | "cs" | "CS" | "sc" | "scn" | "SC" | "SCN" => {}
            _ => return None,
        }
        operands.clear();
    }
    found
}

/// Whether a set of graphics parameters leaves images as they are.
fn changes_nothing(objects: &Objects, resources: &Dict, name: &str) -> Option<bool> {
    let set = objects.dict(&objects.dict(resources, "ExtGState")?, name)?;
    for (key, value) in &set {
        let value = objects.resolve(value)?;
        let harmless = match key.as_str() {
            "ca" | "CA" => value == Object::Number(1.0),
            "BM" => matches!(value.name(), Some("Normal" | "Compatible")),
            "SMask" => value.name() == Some("None"),
            "Type" | "AIS" | "SA" | "OP" | "op" | "OPM" | "SM" | "FL" | "RI" | "LW" | "LC" | "LJ" | "ML"
            | "D" | "TK" | "Font" => true,
            _ => false,
        };
        if !harmless {
            return Some(false);
        }
    }
    Some(true)
}

fn opaque(objects: &Objects, stream: Stream, resources: &Dict) -> Option<PageImage> {
    let entry = |key| objects.entry(&stream.dict, key);
    for key in ["SMask", "Mask", "OC"] {
        if entry(key)? != Object::Null {
            return None;
        }
    }
    if entry("ImageMask")? == Object::Bool(true) || entry("SMaskInData")?.number().unwrap_or(0.0) != 0.0 {
        return None;
    }
    let size = |key| {
        let n = entry(key)?.number()?;
        (n >= 1.0 && n <= u32::MAX as f64).then_some(n as u32)
    };
    let (w, h) = (size("Width")?, size("Height")?);
    let kind = kind(objects, &stream.dict, resources).unwrap_or(Kind::Special);
    Some(PageImage { w, h, kind, stream })
}

fn kind(objects: &Objects, image: &Dict, resources: &Dict) -> Option<Kind> {
    let channels = channels(objects, image, resources)?;
    if objects.entry(image, "Decode")? != Object::Null
        && objects.numbers(image, "Decode")? != [0.0, 1.0].repeat(channels)
    {
        return None;
    }
    let filters = match objects.entry(image, "Filter")? {
        Object::Array(a) => a.iter().map(|o| objects.resolve(o)).collect::<Option<_>>()?,
        Object::Null => vec![],
        o => vec![o],
    };
    let names = filters.iter().map(Object::name).collect::<Option<Vec<_>>>()?;
    let (last, others) = names.split_last().unwrap_or((&"FlateDecode", &[]));
    if others.iter().any(|f| *f != "FlateDecode") {
        return None;
    }
    match *last {
        "DCTDecode" => Some(Kind::Jpeg(channels)),
        "FlateDecode" if objects.entry(image, "BitsPerComponent")?.number() == Some(8.0) => {
            Some(Kind::Samples(channels))
        }
        _ => None,
    }
}

/// 1 for grey and 3 for RGB. Any other colour space needs a conversion.
fn channels(objects: &Objects, image: &Dict, resources: &Dict) -> Option<usize> {
    match objects.entry(image, "ColorSpace")? {
        Object::Name(n) => {
            let changed = objects.dict(resources, "ColorSpace")?;
            match n.as_str() {
                "DeviceGray" if !changed.contains_key("DefaultGray") => Some(1),
                "DeviceRGB" if !changed.contains_key("DefaultRGB") => Some(3),
                _ => None,
            }
        }
        Object::Array(a) => {
            let [kind, profile] = &a[..] else { return None };
            if objects.resolve(kind)?.name() != Some("ICCBased") {
                return None;
            }
            let profile = objects.stream(profile)?;
            let rgb = objects.entry(&profile.dict, "N")?.number() == Some(3.0);
            (rgb && is_srgb(&objects.unpack(&profile, 1 << 20)?.bytes)).then_some(3)
        }
        _ => None,
    }
}

/// Looks for the name in the profile, which is stored in one or two bytes per letter.
fn is_srgb(profile: &[u8]) -> bool {
    let holds = |name: &[u8]| profile.windows(name.len()).any(|w| w == name);
    holds(b"sRGB") || holds(b"s\0R\0G\0B")
}
