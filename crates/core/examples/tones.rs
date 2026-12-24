//! The same pages as scans of different brightness, before and after the correction: tones OUT.png
//! The picture shows part of one page. The table gives the most common dark and bright value of all pages.
use comieye_core::{
    book::{Book, OpenOptions},
    error::Cancel,
    image::{Fit, Levels, Manual, Pixels, RenderSpec, View, decode, render_unit},
    levels::{PageTone, page_levels, sample},
};
use testbooks::{Art, Format, encode, numbered, zip};

const SCANS: [(&str, u8, u8); 4] =
    [("usual scan", 236, 25), ("faded", 205, 85), ("dark paper", 160, 8), ("very faded", 240, 130)];
const PAGES: usize = 9;
const PART: (usize, usize) = (240, 220);
const GAP: usize = 10;

fn most_common(px: &Pixels, values: std::ops::Range<usize>) -> usize {
    let mut counts = [0; 256];
    px.data.iter().step_by(px.channels).for_each(|&v| counts[v as usize] += 1);
    values.max_by_key(|&v| counts[v]).unwrap()
}

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).expect("the path of the picture");
    let dir = tempfile::tempdir()?;
    let cancel = Cancel::default();
    let row = (PART.0 + GAP) * SCANS.len() - GAP;
    let mut picture = vec![128; row * (PART.1 * 2 + GAP)];
    println!("| Scan | Ink before | Ink after | Paper before | Paper after |\n|---|---|---|---|---|");
    for (column, (name, paper, ink)) in SCANS.into_iter().enumerate() {
        let path = dir.path().join("book.zip");
        let pages = numbered(PAGES, Art::new(1800, 2600).tones(paper, ink), Format::Jpeg, "jpg");
        std::fs::write(&path, zip(&pages, false))?;
        let book = Book::open(&path, &OpenOptions::default())?;
        let sizes = book.wait_for_sizes(PAGES, &cancel)?;
        let samples = sample(book.source(), &cancel)?;
        let view = View { w: 3840, h: 2160, fit: Fit::Both, allow_upscale: false };
        let spec = RenderSpec { view, rtl: true, quality: 90, scale: 1.0, turns: 0 };
        let leave = |_, _: &_| (Levels::NONE, Manual::default());
        let correct = |_, px: &Pixels| {
            let levels = page_levels(|| Some(&samples), PageTone::measure(px), 0.3, false);
            (levels.expect("a page with ink on paper"), Manual::default())
        };
        let mut found: [Vec<usize>; 4] = Default::default();
        for page in 0..PAGES {
            let corrections: [&(dyn Fn(usize, &Pixels) -> _ + Sync); 2] = [&leave, &correct];
            for (after, correction) in corrections.into_iter().enumerate() {
                let r = render_unit(&book, &[page], &sizes, &spec, correction, &cancel)?;
                let px = decode(&r.jpeg)?;
                found[after].push(most_common(&px, 0..128 + ink as usize / 4));
                found[2 + after].push(most_common(&px, 128 + ink as usize / 4..256));
                if page == 3 {
                    for y in 0..PART.1 {
                        let from = &px.data[((y + 500) * px.w as usize + 550) * px.channels..];
                        let to = (y + after * (PART.1 + GAP)) * row + column * (PART.0 + GAP);
                        let part = from.iter().step_by(px.channels);
                        picture[to..to + PART.0].iter_mut().zip(part).for_each(|(d, v)| *d = *v);
                    }
                }
            }
        }
        let range = |v: &[usize]| match (v.iter().min().unwrap(), v.iter().max().unwrap()) {
            (a, b) if a == b => a.to_string(),
            (a, b) => format!("{a} to {b}"),
        };
        let [ink, ink_after, paper, paper_after] = found.each_ref().map(|v| range(v));
        println!("| {name} | {ink} | {ink_after} | {paper} | {paper_after} |");
    }
    std::fs::write(out, encode(&picture, row, picture.len() / row, 1, Format::Png))?;
    Ok(())
}
