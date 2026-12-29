use std::path::PathBuf;

use comieye_core::{
    Error, Result,
    book::{Book, OpenOptions, PageData, PageSize, PageSource, open_source},
    error::Cancel,
    image::{Fit, Levels, Manual, Pixels, RenderSpec, View, decode, render_unit},
    thumbs,
};
use testbooks::{
    Art, CODE_CELLS, Format, SMALL, code, page,
    pdf::{self, Page, Pdf, fill, points, xobject, zlib},
};

const NOW: fn() -> Cancel = Cancel::default;

struct Saved {
    path: PathBuf,
    _dir: tempfile::TempDir,
}

fn save(bytes: &[u8]) -> Saved {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.pdf");
    std::fs::write(&path, bytes).unwrap();
    Saved { path, _dir: dir }
}

fn open(bytes: &[u8]) -> Result<Book> {
    Book::open(&save(bytes).path, &OpenOptions::default())
}

fn sizes(book: &Book) -> Vec<PageSize> {
    book.wait_for_sizes(book.len(), &NOW()).unwrap()
}

fn page_number(px: &Pixels) -> Option<usize> {
    let at = |i: usize| px.h as usize / 80 * px.w as usize + (i * 2 + 1) * px.w as usize / (CODE_CELLS * 2);
    let cells: Vec<bool> = (0..CODE_CELLS).map(|i| px.data[at(i) * px.channels] < 128).collect();
    (0..4096).find(|&n| code(n)[..] == cells[..])
}

fn shown(book: &Book, n: usize, w: u32, h: u32) -> Pixels {
    let view = View { w, h, fit: Fit::Both, allow_upscale: false };
    let spec = RenderSpec { view, rtl: true, quality: 95, scale: 1.0, turns: 0 };
    let none = |_, _: &_| (Levels::NONE, Manual::default());
    let r = render_unit(book, &[n], &sizes(book), &spec, &none, &NOW()).unwrap();
    assert_eq!(r.pages, [(n, None)]);
    decode(&r.jpeg).unwrap()
}

const SHEET: (u32, u32) = (SMALL.w as u32, SMALL.h as u32);
const EMBEDDED: PageSize = PageSize::Pixels { w: SHEET.0, h: SHEET.1 };
/// The same page, 0.48 points per pixel, at 150 dots per inch.
const DRAWN: PageSize = PageSize::Scalable { w: SHEET.0, h: SHEET.1 };

#[test]
fn image_pages_are_the_embedded_files() {
    let book = pdf::images(5, |n| if n == 3 { SMALL.color() } else { SMALL });
    let book = open(&book.finish()).unwrap();
    assert_eq!(sizes(&book), [EMBEDDED; 5]);
    for n in 0..5 {
        let PageData::Encoded(bytes) = book.source().read(n, (10, 10), &NOW()).unwrap() else { panic!() };
        assert!(bytes == page(n, if n == 3 { SMALL.color() } else { SMALL }, Format::Jpeg));
    }
}

#[test]
fn every_page_of_a_mixed_book_is_the_expected_one() {
    for bytes in [pdf::mixed().finish(), pdf::mixed().finish_packed(), pdf::mixed().finish_encrypted("")] {
        let book = open(&bytes).unwrap();
        assert_eq!(book.len(), 10);
        for (w, h) in [(1600, 800), (500, 900)] {
            for n in 0..10 {
                assert_eq!(page_number(&shown(&book, n, w, h)), Some(n), "page {n} at {w}x{h}");
            }
        }
    }
    let book = open(&pdf::mixed().finish_packed()).unwrap();
    let turned = PageSize::Scalable { w: SHEET.1, h: SHEET.0 };
    assert_eq!(
        sizes(&book),
        [EMBEDDED, DRAWN, EMBEDDED, DRAWN, DRAWN, DRAWN, turned, EMBEDDED, DRAWN, EMBEDDED]
    );
}

#[test]
fn text_is_drawn_at_the_size_on_screen() {
    let book = open(&pdf::texts(1, 288.0, 422.4).finish()).unwrap();
    for (w, h) in [(300, 440), (1200, 1760), (2400, 3520)] {
        let px = shown(&book, 0, w, h);
        assert_eq!((px.w, px.h), (w, h));
        let row = |y: usize| &px.data[y * w as usize..][..w as usize];
        // Edges of letters stay as steep as the edges of pixels.
        let steepest = |r: &[u8]| r.windows(2).map(|p| p[0].abs_diff(p[1])).max().unwrap();
        let steep = (h as usize / 5..h as usize).filter(|&y| steepest(row(y)) > 180).count();
        assert!(steep > h as usize / 10, "{steep} rows of {h}");
    }
}

#[test]
fn thumbnails_have_the_shape_of_the_page() {
    for ((w, h), want) in
        [((422.4, 288.0), (300, 205)), (points(SMALL), (293, 430)), ((40.0, 400.0), (43, 430))]
    {
        let file = save(&pdf::texts(1, w, h).finish());
        let px = decode(&thumbs::draw(&file.path, &OpenOptions::default(), &NOW()).unwrap()).unwrap();
        assert_eq!((px.w, px.h), want);
    }
}

/// How a page of one image differs from the plain case.
#[derive(Default)]
struct Case<'a> {
    page: &'a str,
    resources: &'a str,
    /// Around the image. `{}` stands for the drawing of the image.
    content: &'a str,
}

/// The size of the page, and its pixels at the size of the image.
fn one_page(case: Case, image: impl FnOnce(&mut Pdf) -> usize) -> (PageSize, Pixels) {
    let mut pdf = Pdf::default();
    let image = image(&mut pdf);
    let (w, h) = points(SMALL);
    let content = if case.content.is_empty() { "{}" } else { case.content };
    let resources = xobject(image) + " " + case.resources;
    let content = content.replace("{}", &fill(w, h));
    pdf.page(Page { w, h, entries: case.page, resources: &resources, content: &content });
    let book = open(&pdf.finish()).unwrap();
    (sizes(&book)[0], book.pixels(0, SHEET, &NOW()).unwrap())
}

const SAMPLES: &str = "/Width 600 /Height 880";

/// An image of one grey value, which can be compressed.
fn flat(pdf: &mut Pdf, value: u8, entries: &str) -> usize {
    let data = zlib(&vec![value; 600 * 880]);
    let color = "/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode";
    pdf.image(&format!("{SAMPLES} {color} {entries}"), data)
}

fn at(px: &Pixels, x: usize, y: usize) -> Vec<u8> {
    px.data[(y * px.w as usize + x) * px.channels..][..px.channels].to_vec()
}

fn near(got: Vec<u8>, want: &[u8]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| a.abs_diff(*b) < 12)
}

#[test]
fn samples_are_read_with_any_row_filter() {
    let rows = |filter: fn(u8, u8, u8, u8) -> u8, kind: u8| {
        let px = |x: usize, y: usize| if x < 600 && y < 880 { (x * 7 + y * y) as u8 } else { 0 };
        let mut out = Vec::new();
        for y in 0..880usize {
            out.push(kind);
            for x in 0..600usize {
                let (left, above) = (px(x.wrapping_sub(1), y), px(x, y.wrapping_sub(1)));
                let corner = px(x.wrapping_sub(1), y.wrapping_sub(1));
                out.push(px(x, y).wrapping_sub(filter(left, above, corner, 0)));
            }
        }
        out
    };
    let paeth = |a: u8, b: u8, c: u8, _: u8| {
        let p = a as i32 + b as i32 - c as i32;
        *[a, b, c].iter().min_by_key(|v| (p - **v as i32).abs()).unwrap()
    };
    let data = [
        rows(|_, _, _, z| z, 0),
        rows(|a, _, _, _| a, 1),
        rows(|_, b, _, _| b, 2),
        rows(|a, b, _, _| ((a as u16 + b as u16) / 2) as u8, 3),
        rows(paeth, 4),
    ];
    for (kind, data) in data.into_iter().enumerate() {
        let (size, px) = one_page(Case::default(), |pdf| {
            let entries = "/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter [/FlateDecode]
                /DecodeParms [<< /Predictor 15 /Columns 600 >>]";
            pdf.image(&format!("{SAMPLES} {entries}"), zlib(&data))
        });
        assert_eq!((size, px.w, px.h, px.channels), (EMBEDDED, 600, 880, 1));
        let right = px.data.iter().enumerate().all(|(i, v)| *v == ((i % 600) * 7 + (i / 600).pow(2)) as u8);
        assert!(right, "filter {kind}");
    }
}

#[test]
fn a_page_that_names_many_objects_again_and_again_is_read_once() {
    let start = std::time::Instant::now();
    let padding = "0 ".repeat(1 << 20);
    let resources = format!("/ExtGState << /G << /SA true /LW [{padding}] >> >>");
    let content = "/G gs ".repeat(100_000) + "{}";
    let case = Case { page: "", resources: &resources, content: &content };
    let (size, _) = one_page(case, |pdf| flat(pdf, 100, ""));
    assert!(!matches!(size, PageSize::Scalable { .. }), "{size:?}");
    // Reading the parameters for each operator would take hours.
    assert!(start.elapsed().as_secs() < 60);
}

#[test]
fn a_page_with_more_than_the_image_is_drawn() {
    let red = "1 0 0 rg 0 0 144 100 re f";
    let state = |entries: &str| format!("/ExtGState << /G << {entries} >> >>");
    let (half, plain) = (state("/ca 0.5"), state("/ca 1 /BM /Normal /SMask /None /SA true"));
    let note = "/Annots [<< /Type /Annot /Subtype /Square /Rect [0 0 144 100] /F 4 >>]";
    let link = "/Annots [<< /Type /Annot /Subtype /Link /Rect [0 0 144 100] >>]";
    let invisible = "{} BT /F1 12 Tf 3 Tr 20 20 Td (hidden text) Tj ET";
    let visible = "{} BT /F1 90 Tf 5 5 Td (HHHH) Tj ET";
    let clipped = "0 0 144 211.2 re W n {}";
    let around = "q 0 0 288 422.4 re W n {} Q";
    let flipped = "0.5 0 0 -0.5 0 422.4 cm 0 0 576 844.8 re W n 2 0 0 -2 0 844.8 cm {}";
    let left = &format!("{{}} {red}");
    let covered = &format!("{red} {{}}");
    let case = |page, resources, content| Case { page, resources, content };
    for (name, case, drawn) in [
        ("plain", case("", "", ""), false),
        ("link", case(link, "", ""), false),
        ("invisible text", case("", "", invisible), false),
        ("clip around the page", case("", "", around), false),
        ("clip in coordinates from the top", case("", "", flipped), false),
        ("harmless parameters", case("", &plain, "/G gs {}"), false),
        ("covered rectangle", case("", "", covered), false),
        ("rectangle", case("", "", left), true),
        ("text", case("", "", visible), true),
        ("clip", case("", "", clipped), true),
        ("transparency", case("", &half, "/G gs {}"), true),
        ("transparency of something else", case("", &half, "q /G gs Q {}"), false),
        ("note", case(note, "", ""), true),
        ("layer", case("", "", "/OC /L BDC {} EMC"), true),
        ("turned", case("/Rotate 180", "", ""), true),
        ("cropped", case("/CropBox [0 0 288 400]", "", ""), true),
        ("upside down", case("", "", "q 1 0 0 -1 0 422.4 cm {} Q"), true),
        ("small", case("", "", "q 0.9 0 0 0.9 0 0 cm {} Q"), true),
        ("on its side", case("", "", "q 0 1 -1 0 288 0 cm {} Q"), true),
    ] {
        let (size, px) = one_page(case, |pdf| flat(pdf, 100, ""));
        assert_eq!(matches!(size, PageSize::Scalable { .. }), drawn, "{name}: {size:?}");
        match name {
            "rectangle" => assert!(near(at(&px, 100, 800), &[255, 0, 0]), "{:?}", at(&px, 100, 800)),
            "clip" => assert_eq!((at(&px, 100, 800), at(&px, 100, 100)), (vec![100], vec![255])),
            "transparency" => assert!(near(at(&px, 100, 100), &[177]), "{:?}", at(&px, 100, 100)),
            _ if !drawn => assert!(px.data.iter().all(|v| *v == 100), "{name}"),
            _ => {}
        }
    }
}

/// Adds a newer version of an image to the end of the file, as programs do that save only what changed. Its place is
/// in a table, or for a hybrid file in the stream that belongs to the table.
fn replace(file: &mut Vec<u8>, image: usize, n: usize, hybrid: bool) {
    let end = String::from_utf8(file[file.len() - 30..].to_vec()).unwrap();
    let older = end.split_whitespace().rev().nth(1).unwrap().to_string();
    let mut add = |number: usize, entries: &str, data: &[u8]| {
        let at = file.len();
        let head = format!("{number} 0 obj\n<< {entries} /Length {} >>\nstream\n", data.len());
        file.extend([head.as_bytes(), data, b"\nendstream\nendobj\n"].concat());
        at
    };
    let entries =
        "/Type /XObject /Subtype /Image /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode";
    let at = add(image, &format!("{entries} {SAMPLES}"), &page(n, SMALL, Format::Jpeg));
    let (places, stream) = if hybrid {
        let entries = format!("/Type /XRef /Size 14 /W [1 4 0] /Index [{image} 1]");
        let row = [&[1][..], &(at as u32).to_be_bytes()].concat();
        ("0 0\n".to_string(), format!("/XRefStm {}", add(13, &entries, &row)))
    } else {
        (format!("{image} 1\n{at:010} 00000 n \n"), String::new())
    };
    let start = file.len();
    let trailer = format!("trailer\n<< /Size 14 /Root 1 0 R /Prev {older} {stream} >>");
    file.extend(format!("xref\n{places}{trailer}\nstartxref\n{start}\n%%EOF\n").bytes());
}

#[test]
fn a_file_that_was_changed_shows_the_newest_images() {
    let mut file = pdf::images(3, |_| SMALL).finish();
    let images = [4, 7, 10];
    replace(&mut file, images[1], 11, false);
    replace(&mut file, images[2], 12, true);
    replace(&mut file, images[1], 13, false);
    let book = open(&file).unwrap();
    for (n, newest) in [0, 13, 12].into_iter().enumerate() {
        let PageData::Encoded(bytes) = book.source().read(n, (10, 10), &NOW()).unwrap() else {
            panic!("page {n} was drawn")
        };
        assert!(bytes == page(newest, SMALL, Format::Jpeg), "page {n} is an older one");
    }
}

#[test]
fn only_images_with_the_usual_colour_profile_are_shown_as_they_are() {
    let art = SMALL.color();
    let two_bytes: Vec<u8> = "sRGB IEC61966-2.1".encode_utf16().flat_map(u16::to_be_bytes).collect();
    let profiles = [(&b"sRGB IEC61966-2.1"[..], true), (&two_bytes, true), (b"Adobe RGB (1998)", false)];
    let mut pdf = Pdf::default();
    for (n, (name, _)) in profiles.iter().enumerate() {
        let profile = [&[0; 200], *name, &[0; 200]].concat();
        let profile = pdf.stream("/N 3 /Filter /FlateDecode", zlib(&profile));
        let color = format!("/ColorSpace [/ICCBased {profile} 0 R] /BitsPerComponent 8 /Filter /DCTDecode");
        let image = pdf.image(&format!("{SAMPLES} {color}"), page(n, art, Format::Jpeg));
        pdf.image_page(art, image);
    }
    let book = open(&pdf.finish()).unwrap();
    assert_eq!(sizes(&book), [EMBEDDED; 3]);
    for (n, (_, usual)) in profiles.iter().enumerate() {
        let data = book.source().read(n, SHEET, &NOW()).unwrap();
        assert_eq!(matches!(data, PageData::Encoded(_)), *usual, "page {n}");
        assert_eq!(page_number(&data.into_pixels().unwrap()), Some(n));
    }
}

#[test]
fn images_that_need_pdfium_have_the_right_colours() {
    let grey = "/ColorSpace /DeviceGray /BitsPerComponent 8";
    let jpeg = |value: u8| testbooks::encode(&vec![value; 600 * 880], 600, 880, 1, Format::Jpeg);
    let inverted =
        |pdf: &mut Pdf| pdf.image(&format!("{SAMPLES} {grey} /Filter /DCTDecode /Decode [1 0]"), jpeg(55));
    let same =
        |pdf: &mut Pdf| pdf.image(&format!("{SAMPLES} {grey} /Filter /DCTDecode /Decode [0 1]"), jpeg(200));
    let packed = |pdf: &mut Pdf| {
        pdf.image(&format!("{SAMPLES} {grey} /Filter [/FlateDecode /DCTDecode]"), zlib(&jpeg(200)))
    };
    let bits = |pdf: &mut Pdf| {
        let entries = "/ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /FlateDecode /Decode [1 0]";
        pdf.image(&format!("{SAMPLES} {entries}"), zlib(&[0xff; 75 * 880]))
    };
    let cmyk = |pdf: &mut Pdf| {
        let entries = "/ColorSpace /DeviceCMYK /BitsPerComponent 8 /Filter /FlateDecode";
        pdf.image(&format!("{SAMPLES} {entries}"), zlib(&[0, 255, 255, 0].repeat(600 * 880)))
    };
    let indexed = |pdf: &mut Pdf| {
        let entries =
            "/ColorSpace [/Indexed /DeviceRGB 1 <000000 0000ff>] /BitsPerComponent 8 /Filter /FlateDecode";
        pdf.image(&format!("{SAMPLES} {entries}"), zlib(&[1; 600 * 880]))
    };
    type Make<'a> = &'a dyn Fn(&mut Pdf) -> usize;
    for (name, make, want) in [
        ("inverted JPEG", &inverted as Make, &[200][..]),
        ("JPEG that is not inverted", &same, &[200]),
        ("compressed JPEG", &packed, &[200]),
        ("black and white", &bits, &[0]),
        ("CMYK", &cmyk, &[237, 28, 36]),
        ("palette", &indexed, &[0, 0, 255]),
    ] {
        let (size, px) = one_page(Case::default(), make);
        assert_eq!(size, EMBEDDED, "{name}");
        for (x, y) in [(1, 1), (300, 440), (598, 878)] {
            assert!(near(at(&px, x, y), want), "{name} at {x},{y}: {:?}", at(&px, x, y));
        }
    }
}

#[test]
fn a_page_with_a_masked_image_is_drawn() {
    let masked = |pdf: &mut Pdf| {
        let mask = flat(pdf, 0, "");
        flat(pdf, 0, &format!("/SMask {mask} 0 R"))
    };
    let (size, px) = one_page(Case::default(), masked);
    assert_eq!((size, at(&px, 300, 440)), (DRAWN, vec![255]));
    let stencil = |pdf: &mut Pdf| {
        pdf.image(
            &format!("{SAMPLES} /ImageMask true /BitsPerComponent 1 /Filter /FlateDecode"),
            zlib(&[0; 75 * 880]),
        )
    };
    let (size, px) = one_page(Case { content: "0 0 1 rg {}", ..Case::default() }, stencil);
    assert_eq!((size, at(&px, 300, 440)), (DRAWN, vec![0, 0, 255]));
}

#[test]
fn files_that_cannot_be_read() {
    let locked = pdf::texts(3, 288.0, 422.4).finish_encrypted("secret");
    assert!(matches!(open(&locked), Err(Error::Encrypted)));
    assert!(matches!(open(b"%PDF-1.7\nthis is not a PDF file\n"), Err(Error::Broken(_))));
    assert!(open(&Pdf::default().finish()).is_err());
    let missing = open_source(&PathBuf::from("/none.pdf"), &OpenOptions::default());
    assert!(matches!(missing, Err(Error::Io(_))));
}

#[test]
fn a_broken_image_reports_an_error_and_the_others_still_show() {
    let mut pdf = pdf::images(2, |_| SMALL);
    let image = pdf.jpeg(SMALL, b"this is not an image".to_vec());
    pdf.image_page(SMALL, image);
    pdf.text_page(3, 288.0, 422.4);
    let book = open(&pdf.finish()).unwrap();
    assert!(matches!(book.pixels(2, SHEET, &NOW()), Err(Error::Broken(_))));
    assert_eq!(page_number(&shown(&book, 1, 600, 880)), Some(1));
    assert_eq!(page_number(&shown(&book, 3, 600, 880)), Some(3));
}

#[test]
fn huge_pages_and_extreme_shapes() {
    let huge = |pdf: &mut Pdf| {
        let entries =
            "/Width 200000 /Height 293333 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode";
        pdf.image(entries, zlib(&[0; 1000]))
    };
    let mut pdf = Pdf::default();
    let image = huge(&mut pdf);
    let (w, h) = points(SMALL);
    pdf.page(Page { w, h, entries: "", resources: &xobject(image), content: &fill(w, h) });
    pdf.text_page(1, 14400.0, 14400.0);
    let book = open(&pdf.finish()).unwrap();
    assert!(matches!(book.pixels(0, SHEET, &NOW()), Err(Error::TooLarge(_))));
    let size = |target| book.pixels(1, target, &NOW()).map(|px| (px.w, px.h)).unwrap();
    assert_eq!(size((0, 0)), (1, 1));
    assert_eq!((size((9, u32::MAX)), size((u32::MAX, 9))), ((9, 1 << 15), (1 << 15, 9)));
}

#[test]
fn thousands_of_pages() {
    let mut pdf = Pdf::default();
    let image = pdf.jpeg(SMALL, page(7, SMALL, Format::Jpeg));
    for n in 0..5000 {
        if n % 2 == 0 { pdf.image_page(SMALL, image) } else { pdf.text_page(n, 288.0, 422.4) }
    }
    let file = save(&pdf.finish_packed());
    let start = std::time::Instant::now();
    let source = open_source(&file.path, &OpenOptions::default()).unwrap();
    let opened = start.elapsed();
    assert_eq!(source.names().len(), 5000);
    assert_eq!(source.size(4998, &NOW()).unwrap(), EMBEDDED);
    assert_eq!(source.size(4999, &NOW()).unwrap(), DRAWN);
    println!("opened in {opened:?}, two sizes known after {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn many_threads_and_books_at_once() {
    let files: Vec<Saved> = (0..3).map(|_| save(&pdf::mixed().finish_packed())).collect();
    std::thread::scope(|s| {
        for t in 0..12 {
            let path = &files[t % 3].path;
            s.spawn(move || {
                for _ in 0..3 {
                    let book = Book::open(path, &OpenOptions::default()).unwrap();
                    for n in 0..10 {
                        assert_eq!(page_number(&shown(&book, (n + t) % 10, 400, 500)), Some((n + t) % 10));
                    }
                }
            });
        }
    });
}

/// Every page must give a result or an error, whatever the file holds.
fn read_all(bytes: &[u8]) -> usize {
    let file = save(bytes);
    let Ok(source) = open_source(&file.path, &OpenOptions::default()) else { return 0 };
    let read = |n: usize, s: &dyn PageSource| {
        let _ = s.size(n, &NOW());
        if let Ok(PageData::Encoded(b)) = s.read(n, (60, 88), &NOW()) {
            let _ = decode(&b);
        }
    };
    let count = source.names().len().min(12);
    (0..count).for_each(|n| read(n, &*source));
    count
}

#[test]
fn damaged_files_do_not_crash() {
    let tiny = Art::new(160, 240);
    let book = |packed: bool| {
        let mut pdf = pdf::images(2, |_| tiny);
        pdf.text_page(2, 100.0, 150.0);
        flat(&mut pdf, 9, "");
        if packed { pdf.finish_packed() } else { pdf.finish() }
    };
    let mut seed = 1u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (seed >> 33) as usize % below
    };
    let mut readable = 0;
    let rounds = std::env::var("DAMAGE_ROUNDS").map_or(150, |r| r.parse().unwrap());
    for good in [book(false), book(true)] {
        // Structure is rare compared to image data, so most of the damage goes there.
        let structure: Vec<usize> = (0..good.len()).filter(|&i| good[i..].starts_with(b"obj\n")).collect();
        for round in 0..rounds {
            let mut bad = good.clone();
            match round % 4 {
                0 => bad.truncate(random(good.len())),
                1 => {
                    let from = random(good.len() - 1);
                    bad.drain(from..(from + 1 + random(400)).min(good.len()));
                }
                _ => {
                    for _ in 0..1 + random(4) {
                        let at = structure[random(structure.len())] + random(200);
                        let new = [b' ', b'9', b'/', b'<', b'>', b'[', b'-', random(256) as u8][random(8)];
                        if let Some(b) = bad.get_mut(at) {
                            *b = new;
                        }
                    }
                }
            }
            readable += read_all(&bad);
        }
    }
    assert!(readable > rounds, "only {readable} pages were reached");
}

#[test]
fn files_made_to_do_harm() {
    let head = "%PDF-1.5\n";
    let file = |objects: &str, trailer: &str| {
        let body = format!("{head}{objects}");
        let start = body.len();
        format!("{body}xref\n0 1\n0000000000 65535 f \n{trailer}\nstartxref\n{start}\n%%EOF")
    };
    let deep = "[".repeat(100_000);
    for bytes in [
        file("", "trailer << /Root 1 0 R /Prev 9 >>"),
        file("", "4294967290 99999999999 trailer << >>"),
        file(
            "1 0 obj << /Type /Catalog /Pages 1 0 R /Kids [1 0 R] /Count 1 >> endobj\n",
            "trailer << /Root 1 0 R >>",
        ),
        file(&format!("1 0 obj {deep}"), "trailer << /Root 1 0 R >>"),
        format!("{head}{deep}\nstartxref\n9\n%%EOF"),
        format!("{head}startxref\n99999999999999999999999\n%%EOF"),
        format!(
            "{head}1 0 obj << /Type /XRef /W [99999999999999999999 8 8] /Size 9e9 /Length 0 >> stream\n\nendstream endobj\nstartxref\n9\n%%EOF"
        ),
        format!(
            "{head}1 0 obj << /Type /XRef /W [0 0 0] /Index [18446744073709551615 9] /Length 0 >> stream\n\nendstream endobj\nstartxref\n9\n%%EOF"
        ),
    ] {
        read_all(bytes.as_bytes());
    }

    // A page that unpacks to far more than it should, and forms that draw each other without end.
    let mut pdf = Pdf::default();
    let bomb = pdf.stream("/Filter /FlateDecode", zlib(&vec![b' '; 300 << 20]));
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 9 9]";
    let next = bomb + 2;
    pdf.stream(&format!("{form} /Resources << /XObject << /X {next} 0 R >> >>"), b"/X Do /X Do".to_vec());
    pdf.stream(
        &format!("{form} /Resources << /XObject << /X {} 0 R >> >>", bomb + 1),
        b"/X Do /X Do".to_vec(),
    );
    let resources = format!("/XObject << /X {next} 0 R >>");
    for content in ["/X Do".to_string(), " ".repeat(5 << 20) + "/X Do"] {
        pdf.page(Page { w: 9.0, h: 9.0, entries: "", resources: &resources, content: &content });
    }
    let padded = [&vec![b' '; 101 << 20][..], b"/X Do"].concat();
    let padded = pdf.stream("/Filter /FlateDecode", zlib(&padded));
    for (content, resources) in [(padded, &resources[..]), (bomb, "")] {
        let entries = format!("/Contents {content} 0 R");
        pdf.page(Page { w: 9.0, h: 9.0, entries: &entries, resources, content: "" });
    }
    let book = open(&pdf.finish()).unwrap();
    for n in 0..3 {
        assert!(matches!(book.pixels(n, (9, 9), &NOW()), Err(Error::TooLarge(_))), "page {n}");
    }
    assert!(book.pixels(3, (9, 9), &NOW()).is_ok());
}

/// Each form draws the next one twice. No reader but PDFium understands the encrypted and the damaged file.
#[test]
fn forms_that_multiply_do_not_use_up_the_memory() {
    let book = || {
        let mut pdf = Pdf::default();
        let form = "/Type /XObject /Subtype /Form /BBox [0 0 9 9]";
        let mut inner = pdf.stream(form, b"0 0 9 9 re f".to_vec());
        for _ in 0..30 {
            let resources = format!("/Resources << /XObject << /X {inner} 0 R >> >>");
            inner = pdf.stream(&format!("{form} {resources}"), b"/X Do /X Do".to_vec());
        }
        let resources = format!("/XObject << /X {inner} 0 R >>");
        pdf.page(Page { w: 9.0, h: 9.0, entries: "", resources: &resources, content: "/X Do" });
        pdf.text_page(1, 288.0, 422.4);
        pdf
    };
    let mut damaged = book().finish();
    let start = damaged.windows(9).rposition(|w| w == b"startxref").unwrap();
    damaged.truncate(start);
    for bytes in [book().finish(), book().finish_encrypted(""), damaged] {
        let book = open(&bytes).unwrap();
        assert!(matches!(book.pixels(0, (9, 9), &NOW()), Err(Error::TooLarge(_))));
        assert_eq!(page_number(&shown(&book, 1, 600, 880)), Some(1));
    }
}
