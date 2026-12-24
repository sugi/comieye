//! PDF files written by hand, so that a test decides about every entry of a page.

use std::{fmt::Write as _, fs, path::Path};

use anyhow::Result;

use super::{Art, CODE_CELLS, Format, SMALL, code, draw, encode, page, pages, random};

const CATALOG: usize = 1;
const PAGES: usize = 2;
const FONT: usize = 3;
const ID: [u8; 16] = *b"comieye-testbook";

/// Objects in the order of their numbers, starting at 1.
pub struct Pdf {
    objects: Vec<Object>,
    pages: Vec<usize>,
}

struct Object {
    dict: String,
    data: Option<Vec<u8>>,
}

/// One page. `entries` are added to the page as they are, such as `/Rotate 90`.
pub struct Page<'a> {
    pub w: f64,
    pub h: f64,
    pub entries: &'a str,
    /// Entries of the resource dictionary besides the font `/F1`.
    pub resources: &'a str,
    pub content: &'a str,
}

impl Default for Pdf {
    fn default() -> Self {
        let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
        let fixed = ["<< /Type /Catalog /Pages 2 0 R >>", "", font];
        Self { objects: fixed.map(|d| Object { dict: d.into(), data: None }).into(), pages: vec![] }
    }
}

impl Pdf {
    pub fn add(&mut self, dict: impl Into<String>) -> usize {
        self.objects.push(Object { dict: dict.into(), data: None });
        self.objects.len()
    }

    /// `entries` are those of the stream dictionary, without `/Length`.
    pub fn stream(&mut self, entries: &str, data: Vec<u8>) -> usize {
        let dict = format!("<< {entries} /Length {} >>", data.len());
        self.objects.push(Object { dict, data: Some(data) });
        self.objects.len()
    }

    pub fn page(&mut self, p: Page) {
        let content = self.stream("", p.content.as_bytes().to_vec());
        let page = self.add(format!(
            "<< /Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {} {}] /Contents {content} 0 R
            /Resources << /Font << /F1 {FONT} 0 R >> {} >> {} >>",
            p.w, p.h, p.resources, p.entries
        ));
        self.pages.push(page);
    }

    /// `entries` of the image must include its size.
    pub fn image(&mut self, entries: &str, data: Vec<u8>) -> usize {
        self.stream(&format!("/Type /XObject /Subtype /Image {entries}"), data)
    }

    pub fn jpeg(&mut self, a: Art, jpeg: Vec<u8>) -> usize {
        let color = if a.color { "/DeviceRGB" } else { "/DeviceGray" };
        let size = format!("/Width {} /Height {} /BitsPerComponent 8", a.w, a.h);
        self.image(&format!("{size} /ColorSpace {color} /Filter /DCTDecode"), jpeg)
    }

    /// One image that fills the page, at 150 dots per inch.
    pub fn image_page(&mut self, a: Art, image: usize) {
        let (w, h) = points(a);
        let (resources, content) = (xobject(image), fill(w, h));
        self.page(Page { w, h, entries: "", resources: &resources, content: &content });
    }

    pub fn text_page(&mut self, number: usize, w: f64, h: f64) {
        self.page(Page { w, h, entries: "", resources: "", content: &text(number, w, h) });
    }

    fn close(&mut self) {
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        self.objects[PAGES - 1].dict =
            format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", self.pages.len());
    }

    /// A file with a cross-reference table, as in PDF 1.4.
    pub fn finish(mut self) -> Vec<u8> {
        self.close();
        self.write("", |_, data| data)
    }

    /// Opens without a password when `password` is empty, but is encrypted all the same.
    pub fn finish_encrypted(mut self, password: &str) -> Vec<u8> {
        self.close();
        let pad = |p: &str| -> Vec<u8> { p.bytes().chain(PADDING).take(32).collect() };
        let owner = rc4(&md5::compute(pad("owner")).0[..5], pad(password));
        let permissions = -4i32;
        let parts = [pad(password), owner.clone(), permissions.to_le_bytes().to_vec(), ID.to_vec()];
        let key = md5::compute(parts.concat()).0[..5].to_vec();
        let user = rc4(&key, PADDING.to_vec());
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let encrypt = format!(
            "/Encrypt << /Filter /Standard /V 1 /R 2 /O <{}> /U <{}> /P {permissions} >>",
            hex(&owner),
            hex(&user)
        );
        self.write(&encrypt, |number, data| {
            let salt = [&key[..], &number.to_le_bytes()[..3], &[0, 0]].concat();
            rc4(&md5::compute(salt).0[..10], data)
        })
    }

    fn write(self, trailer: &str, change: impl Fn(u32, Vec<u8>) -> Vec<u8>) -> Vec<u8> {
        let mut out = HEADER.to_vec();
        let mut places = Vec::new();
        for (i, o) in self.objects.into_iter().enumerate() {
            places.push(out.len());
            out.extend(format!("{} 0 obj\n{}\n", i + 1, o.dict).bytes());
            if let Some(data) = o.data {
                out.extend(b"stream\n");
                out.extend(change(i as u32 + 1, data));
                out.extend(b"\nendstream\n");
            }
            out.extend(b"endobj\n");
        }
        let (start, size) = (out.len(), places.len() + 1);
        let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
        places.iter().for_each(|p| writeln!(end, "{p:010} 00000 n ").unwrap());
        let id: String = ID.iter().map(|b| format!("{b:02x}")).collect();
        writeln!(end, "trailer\n<< /Size {size} /Root {CATALOG} 0 R /ID [<{id}> <{id}>] {trailer} >>")
            .unwrap();
        out.extend(format!("{end}startxref\n{start}\n%%EOF\n").bytes());
        out
    }

    /// A file whose dictionaries are packed into compressed streams, as in PDF 1.5 and later.
    pub fn finish_packed(mut self) -> Vec<u8> {
        self.close();
        let mut out = HEADER.to_vec();
        let (pack, xref) = (self.objects.len() + 1, self.objects.len() + 2);
        let (mut index, mut packed) = (String::new(), String::new());
        let mut rows = vec![[0u8; 7]];
        let row = |kind: u8, a: usize, b: u16| {
            let (a, b) = ((a as u32).to_be_bytes(), b.to_be_bytes());
            [kind, a[0], a[1], a[2], a[3], b[0], b[1]]
        };
        let mut inside = 0;
        for (i, o) in self.objects.into_iter().enumerate() {
            let number = i + 1;
            let Some(data) = o.data else {
                write!(index, "{number} {} ", packed.len()).unwrap();
                packed += &format!("{}\n", o.dict);
                rows.push(row(2, pack, inside));
                inside += 1;
                continue;
            };
            rows.push(row(1, out.len(), 0));
            out.extend(format!("{number} 0 obj\n{}\nstream\n", o.dict).bytes());
            out.extend(data);
            out.extend(b"\nendstream\nendobj\n");
        }
        let mut save = |number: usize, entries: String, data: Vec<u8>| {
            let at = out.len();
            let data = zlib(&data);
            let length = data.len();
            out.extend(
                format!("{number} 0 obj\n<< {entries} /Filter /FlateDecode /Length {length} >>\nstream\n")
                    .bytes(),
            );
            out.extend(data);
            out.extend(b"\nendstream\nendobj\n");
            at
        };
        let first = index.len();
        let entries = format!("/Type /ObjStm /N {inside} /First {first}");
        rows.push(row(1, save(pack, entries, (index + &packed).into_bytes()), 0));
        // Each row stores the difference from the one above, as most writers do.
        let mut above = [0; 7];
        let mut table = Vec::new();
        for r in &rows {
            table.push(2);
            table.extend(r.iter().zip(above).map(|(a, b)| a.wrapping_sub(b)));
            above = *r;
        }
        let entries = format!(
            "/Type /XRef /Size {xref} /Root {CATALOG} 0 R /W [1 4 2] /DecodeParms << /Predictor 12 /Columns 7 >>"
        );
        let start = save(xref, entries, table);
        out.extend(format!("startxref\n{start}\n%%EOF\n").bytes());
        out
    }
}

const HEADER: &[u8] = b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n";
const PADDING: [u8; 32] = [
    0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08, 0x2e,
    0x2e, 0x00, 0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c, 0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a,
];

fn rc4(key: &[u8], mut data: Vec<u8>) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    for b in &mut data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        *b ^= s[s[i as usize].wrapping_add(s[j as usize]) as usize];
    }
    data
}

pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut e, data).unwrap();
    e.finish().unwrap()
}

pub fn points(a: Art) -> (f64, f64) {
    (a.w as f64 * 0.48, a.h as f64 * 0.48)
}

/// Makes an image available as `/Im0`.
pub fn xobject(image: usize) -> String {
    format!("/XObject << /Im0 {image} 0 R >>")
}

/// Draws `/Im0` over the whole page.
pub fn fill(w: f64, h: f64) -> String {
    format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q\n")
}

/// The page number strip as black rectangles.
pub fn strip(number: usize, w: f64, h: f64) -> String {
    let cell = w / CODE_CELLS as f64;
    let black = code(number).into_iter().enumerate().filter(|c| c.1);
    let mut out = String::from("0 g\n");
    for (i, _) in black {
        writeln!(out, "{:.3} {:.3} {cell:.3} {:.3} re f", i as f64 * cell, h - h / 40.0, h / 40.0).unwrap();
    }
    out
}

/// The strip, a heading and lines of words.
pub fn text(number: usize, w: f64, h: f64) -> String {
    const WORDS: [&str; 12] =
        ["paper", "ink", "panel", "margin", "Hill", "light", "the", "of", "and", "Reader", "quiet", "window"];
    let mut rnd = random(number);
    let mut out = strip(number, w, h);
    writeln!(out, "BT /F1 28 Tf 30 {:.1} Td (Page {}) Tj ET", h - 60.0, number + 1).unwrap();
    writeln!(out, "BT /F1 10 Tf 14 TL 30 {:.1} Td", h - 90.0).unwrap();
    for _ in 0..((h - 130.0) / 14.0) as usize {
        let line: Vec<&str> = (0..(w / 40.0) as usize).map(|_| WORDS[rnd() % WORDS.len()]).collect();
        writeln!(out, "({}) Tj T*", line.join(" ")).unwrap();
    }
    out + "ET\n"
}

pub fn images(count: usize, art: impl Fn(usize) -> Art + Sync) -> Pdf {
    let mut pdf = Pdf::default();
    let jpegs = pages(count, |n| (String::new(), page(n, art(n), Format::Jpeg)));
    for (n, (_, jpeg)) in jpegs.into_iter().enumerate() {
        let image = pdf.jpeg(art(n), jpeg);
        pdf.image_page(art(n), image);
    }
    pdf
}

pub fn texts(count: usize, w: f64, h: f64) -> Pdf {
    let mut pdf = Pdf::default();
    (0..count).for_each(|n| pdf.text_page(n, w, h));
    pdf
}

/// Pages where the image alone would be wrong or incomplete, between pages where it is enough.
pub fn mixed() -> Pdf {
    let mut pdf = Pdf::default();
    let (w, h) = points(SMALL);
    let jpeg = |pdf: &mut Pdf, n: usize, a: Art| pdf.jpeg(a, page(n, a, Format::Jpeg));

    let image = jpeg(&mut pdf, 0, SMALL);
    pdf.image_page(SMALL, image);
    pdf.text_page(1, w, h);
    let image = jpeg(&mut pdf, 2, SMALL.color());
    pdf.image_page(SMALL, image);

    let image = jpeg(&mut pdf, 3, SMALL);
    let stamp = "1 0 0 rg 60 60 80 40 re f BT /F1 24 Tf 60 120 Td (Stamp) Tj ET";
    let content = fill(w, h) + stamp;
    pdf.page(Page { w, h, entries: "", resources: &xobject(image), content: &content });

    // Stored on its side, and turned by the page.
    let a = Art { w: SMALL.h, h: SMALL.w, ..SMALL };
    let turned = encode(&turn_left(&draw(4, SMALL), SMALL.w, SMALL.h), a.w, a.h, 1, Format::Jpeg);
    let image = pdf.jpeg(a, turned);
    pdf.page(Page { w: h, h: w, entries: "/Rotate 90", resources: &xobject(image), content: &fill(h, w) });

    // The page shows only the inner part of the image.
    let border = 60;
    let a = Art { w: SMALL.w + border * 2, h: SMALL.h + border * 2, ..SMALL };
    let image = pdf.jpeg(a, encode(&framed(&draw(5, SMALL), SMALL, border), a.w, a.h, 1, Format::Jpeg));
    let (wide, high) = points(a);
    let edge = border as f64 * 0.48;
    pdf.page(Page {
        w: wide,
        h: high,
        entries: &format!("/CropBox [{edge} {edge} {} {}]", wide - edge, high - edge),
        resources: &xobject(image),
        content: &fill(wide, high),
    });

    pdf.text_page(6, h, w);
    let size = format!("/Width {} /Height {} /BitsPerComponent 8", SMALL.w, SMALL.h);
    let entries = format!("{size} /ColorSpace /DeviceGray /Filter /FlateDecode");
    let image = pdf.image(&entries, zlib(&draw(7, SMALL)));
    pdf.image_page(SMALL, image);
    pdf.text_page(8, w, h);
    let image = jpeg(&mut pdf, 9, SMALL);
    pdf.image_page(SMALL, image);
    pdf
}

fn turn_left(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    (0..w * h).map(|i| px[(i % h) * w + (w - 1 - i / h)]).collect()
}

fn framed(px: &[u8], a: Art, border: usize) -> Vec<u8> {
    let w = a.w + border * 2;
    let mut out = vec![0; w * (a.h + border * 2)];
    for (row, line) in px.chunks_exact(a.w).enumerate() {
        out[(row + border) * w + border..][..a.w].copy_from_slice(line);
    }
    out
}

pub fn write_set(dir: &Path) -> Result<()> {
    let (w, h) = points(SMALL);
    fs::write(dir.join("image.pdf"), images(9, |_| SMALL).finish())?;
    fs::write(dir.join("text.pdf"), texts(9, w, h).finish())?;
    fs::write(dir.join("mixed.pdf"), mixed().finish_packed())?;
    fs::write(dir.join("password.pdf"), texts(3, w, h).finish_encrypted("secret"))?;

    let mut broken = images(2, |_| SMALL);
    let image = broken.jpeg(SMALL, b"this is not an image".to_vec());
    broken.image_page(SMALL, image);
    broken.text_page(3, w, h);
    fs::write(dir.join("broken-page.pdf"), broken.finish())?;
    fs::write(dir.join("broken.pdf"), b"%PDF-1.7\nthis is not a PDF file\n")?;
    Ok(())
}

/// Large books. The pages of `image.pdf` are those of `standard.zip`.
pub fn write_bench(dir: &Path) -> Result<()> {
    let art = Art::new(1800, 2600);
    let save = |name: &str, make: &dyn Fn() -> Pdf| {
        let path = dir.join(name);
        if path.exists() { Ok(()) } else { fs::write(path, make().finish()) }
    };
    save("image.pdf", &|| images(200, |n| if n % 25 == 0 { art.color() } else { art }))?;
    save("text.pdf", &|| texts(200, 432.0, 624.0))?;
    Ok(())
}
