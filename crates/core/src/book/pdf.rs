//! PDF books. A page that is one image over the whole page gives that image. PDFium draws the others.

mod forms;
mod images;
mod objects;

use std::{
    io::{self, Cursor, Seek, SeekFrom},
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use pdfium_render::prelude::*;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::*;
use crate::image::{MAX_PIXELS, Pixels, is_coloured, without_unused_colour};
use images::{Kind, PageImage};
use objects::Objects;

/// Sets the "original size" of pages that have no pixels of their own.
const DOTS_PER_INCH: f32 = 150.0;
/// A document that has read more bytes than this is opened again.
const MAX_HELD: u64 = 64 << 20;
const LIBRARY_VARIABLE: &str = "COMIEYE_PDFIUM";

/// PDFium allows one call at a time in the whole process, and drawing a page takes several.
static PDFIUM: Mutex<Option<&'static Pdfium>> = Mutex::new(None);

type Lock = MutexGuard<'static, Option<&'static Pdfium>>;

fn lock() -> Lock {
    PDFIUM.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pdfium() -> Result<(&'static Pdfium, Lock)> {
    let mut lock = lock();
    let pdfium = match *lock {
        Some(p) => p,
        None => {
            let path = library()?;
            let bindings = Pdfium::bind_to_library(&path)
                .map_err(|e| Error::Broken(format!("PDF books need {}: {e}", path.display())))?;
            lock.insert(Box::leak(Box::new(Pdfium::new(bindings))))
        }
    };
    Ok((pdfium, lock))
}

/// Next to the program, or in the `lib` folder of the installation or of the repository.
fn library() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(LIBRARY_VARIABLE) {
        return Ok(path.into());
    }
    let name = Pdfium::pdfium_platform_library_name();
    let program = std::env::current_exe()?;
    let folder = program.parent().unwrap_or(Path::new("."));
    let places = [".", "../lib", "../../lib"].map(|f| folder.join(f).join(&name));
    places.into_iter().find(|p| p.exists()).ok_or_else(|| {
        let name = name.display();
        Error::Incomplete(format!(
            "PDF books need {name}, which is not installed. Set {LIBRARY_VARIABLE} to its path"
        ))
    })
}

fn error(e: PdfiumError) -> Error {
    use PdfiumInternalError::*;
    match e {
        PdfiumError::IoError(e) => e.into(),
        PdfiumError::PdfiumLibraryInternalError(PasswordError | SecurityError) => Error::Encrypted,
        PdfiumError::PdfiumLibraryInternalError(FormatError) => Error::Broken("damaged PDF file".into()),
        PdfiumError::PdfiumLibraryInternalError(_) => Error::Broken("damaged PDF page".into()),
        e => Error::broken(e),
    }
}

/// The file as PDFium reads it.
struct Counted {
    file: File,
    bytes: Arc<AtomicU64>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        self.bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for Counted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// A document that is only touched while PDFium is locked, also when it is closed.
struct Document {
    file: File,
    open: Mutex<Option<Opened>>,
}

struct Opened {
    document: PdfDocument<'static>,
    /// Read since it was opened. PDFium keeps all of it in memory.
    bytes: Arc<AtomicU64>,
}

impl Opened {
    fn new(pdfium: &'static Pdfium, file: &File) -> Result<Self> {
        let bytes = Arc::new(AtomicU64::new(0));
        let reader = Counted { file: file.try_clone()?, bytes: bytes.clone() };
        let document = pdfium.load_pdf_from_reader(reader, None).map_err(error)?;
        bytes.store(0, Ordering::Relaxed);
        Ok(Self { document, bytes })
    }
}

impl Document {
    fn open(file: File) -> Result<Self> {
        let (pdfium, _lock) = pdfium()?;
        let open = Mutex::new(Some(Opened::new(pdfium, &file)?));
        Ok(Self { file, open })
    }

    fn with<T>(&self, f: impl FnOnce(&PdfPages<'static>) -> Result<T>) -> Result<T> {
        let (pdfium, _lock) = pdfium()?;
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if open.as_ref().is_none_or(|o| o.bytes.load(Ordering::Relaxed) > MAX_HELD) {
            // Two at once would need twice the memory.
            *open = None;
            *open = Some(Opened::new(pdfium, &self.file)?);
        }
        f(open.as_ref().expect("opened above").document.pages())
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        let _lock = lock();
        self.open.get_mut().unwrap_or_else(PoisonError::into_inner).take();
    }
}

pub struct PdfBook {
    names: Vec<String>,
    document: Document,
    structure: OnceLock<Option<(Objects, Vec<objects::Page>)>>,
}

pub fn open(path: &Path, _: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    let document = Document::open(File::open(path)?)?;
    let count = document.with(|pages| Ok(pages.len()))?;
    if count < 1 {
        return Err(Error::NotABook);
    }
    let names = (1..=count).map(|n| format!("{n:04}")).collect();
    Ok(Arc::new(PdfBook { names, document, structure: OnceLock::new() }))
}

impl PdfBook {
    /// What can be read without PDFium. It is missing for encrypted files and for many damaged ones.
    fn entries(&self, page: usize) -> Option<(&Objects, objects::Dict)> {
        let read = || {
            let objects = Objects::open(self.document.file.try_clone().ok()?)?;
            let pages = objects.pages()?;
            (pages.len() == self.names.len()).then_some((objects, pages))
        };
        let (objects, pages) = self.structure.get_or_init(read).as_ref()?;
        Some((objects, objects.page(&pages[page])?))
    }

    /// The image that is the whole page.
    fn image(&self, page: usize) -> Option<(&Objects, PageImage)> {
        let (objects, entries) = self.entries(page)?;
        Some((objects, images::page_image(objects, &entries)?))
    }

    /// `None` when only PDFium can show the page as it should be.
    fn embedded(&self, page: usize) -> Result<Option<PageData>> {
        let Some((objects, image)) = self.image(page) else { return Ok(None) };
        let PageImage { w, h, kind, stream } = image;
        match kind {
            Kind::Special => Ok(None),
            Kind::Jpeg(channels) => {
                let Some(mut data) = objects.unpack(&stream, MAX_PAGE_BYTES) else { return Ok(None) };
                if data.filter.is_some_and(|(_, parms)| parms.contains_key("ColorTransform")) {
                    return Ok(None);
                }
                let start = data.bytes.windows(3).position(|b| b == [0xff, 0xd8, 0xff]);
                let start = start.ok_or(Error::Broken("the image of this page is damaged".into()))?;
                data.bytes.drain(..start);
                Ok(is_plain_jpeg(&data.bytes, w, h, channels).then_some(PageData::Encoded(data.bytes)))
            }
            Kind::Samples(channels) => {
                let pixels = w as u64 * h as u64;
                if pixels > MAX_PIXELS {
                    return Err(Error::TooLarge("page"));
                }
                let size = pixels * channels as u64;
                // Predictors add a byte to each row, and some files have a few bytes too many at the end.
                let Some(data) = objects.unpack(&stream, size + h as u64 + (64 << 10)) else {
                    return Ok(None);
                };
                let mut data = data.bytes;
                if (data.len() as u64) < size {
                    return Ok(None);
                }
                data.truncate(size as usize);
                Ok(Some(PageData::Pixels(without_unused_colour(Pixels { w, h, channels, data }))))
            }
        }
    }

    fn draw(&self, page: usize, target: (u32, u32), cancel: &Cancel) -> Result<Pixels> {
        if self.entries(page).is_some_and(|(objects, page)| !forms::are_drawable(objects, &page)) {
            return Err(Error::TooLarge("page"));
        }
        let (w, h) = within_limits(target);
        // Zeros need little memory until PDFium draws over them, and many pages can be waiting for that.
        let mut bgrx = vec![0; w as usize * h as usize * 4];
        self.document.with(|pages| {
            cancel.check()?;
            let page = pages.get(page as PdfPageIndex).map_err(error)?;
            let (w, h) = (w as i32, h as i32);
            let mut bitmap = PdfBitmap::from_bytes(w, h, PdfBitmapFormat::BGRx, &mut bgrx).map_err(error)?;
            let config = PdfRenderConfig::new().set_fixed_size(w, h).set_reverse_byte_order(false);
            page.render_into_bitmap_with_config(&mut bitmap, &config).map_err(error)
        })?;
        if bgrx.chunks_exact(4).any(|p| is_coloured([p[2], p[1], p[0]])) {
            let data = bgrx.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
            return Ok(Pixels { w, h, channels: 3, data });
        }
        Ok(Pixels { w, h, channels: 1, data: bgrx.chunks_exact(4).map(|p| p[1]).collect() })
    }
}

impl PageSource for PdfBook {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, target: (u32, u32), cancel: &Cancel) -> Result<PageData> {
        if page >= self.names.len() {
            return Err(Error::NoSuchPage);
        }
        match self.embedded(page)? {
            Some(data) => Ok(data),
            None => self.draw(page, target, cancel).map(PageData::Pixels),
        }
    }

    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
        if page >= self.names.len() {
            return Err(Error::NoSuchPage);
        }
        if let Some((_, PageImage { w, h, .. })) = self.image(page) {
            return Ok(PageSize::Pixels { w, h });
        }
        cancel.check()?;
        let size = self.document.with(|pages| pages.page_size(page as PdfPageIndex).map_err(error))?;
        let pixels = |p: PdfPoints| (p.value * DOTS_PER_INCH / 72.0).round().clamp(1.0, 1e6) as u32;
        Ok(PageSize::Scalable { w: pixels(size.width()), h: pixels(size.height()) })
    }
}

/// Whether the decoder for image files gives the same picture as PDFium would.
fn is_plain_jpeg(bytes: &[u8], w: u32, h: u32, channels: usize) -> bool {
    let limits = DecoderOptions::default().set_max_width(65535).set_max_height(65535);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(bytes), limits);
    let size = |i: zune_jpeg::ImageInfo| (i.width as u32, i.height as u32, i.components as usize);
    d.decode_headers().is_ok() && d.info().map(size) == Some((w, h, channels))
}

fn within_limits((w, h): (u32, u32)) -> (u32, u32) {
    let (w, h) = (w.clamp(1, 1 << 15), h.clamp(1, 1 << 15));
    let shrink = (MAX_PIXELS as f64 / (w as f64 * h as f64)).sqrt().min(1.0);
    let fit = |v: u32| ((v as f64 * shrink) as u32).max(1);
    if shrink < 1.0 { (fit(w), fit(h)) } else { (w, h) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_pages_stay_within_the_limits() {
        for (target, want) in
            [((0, 0), (1, 1)), ((2160, 3840), (2160, 3840)), ((10_000, 10_000), (10_000, 10_000))]
        {
            assert_eq!(within_limits(target), want);
        }
        for target in [(u32::MAX, u32::MAX), (20_000, 10_000), (10_001, 10_000)] {
            let (w, h) = within_limits(target);
            let pixels = w as u64 * h as u64;
            assert!(pixels <= MAX_PIXELS && pixels > MAX_PIXELS / 100 * 99, "{w}x{h}");
        }
    }
}
