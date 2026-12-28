//! PDF books. A page that is one image over the whole page gives that image. PDFium draws the others, in a process
//! of its own.

pub mod drawer;
mod images;
mod objects;

use std::{
    io::{self, Cursor, Seek, SeekFrom},
    path::PathBuf,
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
};

use pdfium_render::prelude::*;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{shared_file::SharedFile, *};
use crate::image::{MAX_PIXELS, Pixels, check_size, is_coloured, without_unused_colour};
use images::{Kind, PageImage};
use objects::Objects;

/// Sets the "original size" of pages that have no pixels of their own.
const DOTS_PER_INCH: f32 = 150.0;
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
                .map_err(|e| Error::Incomplete(format!("PDF books need {}: {e}", path.display())))?;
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
    beside_program(&[".", "../lib", "../../lib"], &name).ok_or_else(|| {
        let name = name.display();
        Error::Incomplete(format!(
            "PDF books need {name}, which is not installed. Set {LIBRARY_VARIABLE} to its path"
        ))
    })
}

fn beside_program(folders: &[&str], name: impl AsRef<Path>) -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    // On macOS it can be a link to the program.
    let program = program.canonicalize().unwrap_or(program);
    folders
        .iter()
        .map(|f| program.parent().unwrap_or(Path::new(".")).join(f).join(&name))
        .find(|p| p.exists())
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

/// A document that is only touched while PDFium is locked, also when it is closed.
struct Document {
    file: File,
    open: Mutex<Option<PdfDocument<'static>>>,
}

fn load(pdfium: &'static Pdfium, file: &File) -> Result<PdfDocument<'static>> {
    let failed = Arc::<OnceLock<i32>>::default();
    let source = Source { file: SharedFile::new(file.try_clone()?)?, failed: failed.clone() };
    let document = pdfium.load_pdf_from_reader(source, None);
    match failed.get() {
        Some(&n) => Err(io::Error::from_raw_os_error(n).into()),
        None => document.map_err(error),
    }
}

/// To PDFium a read that fails is the end of the file. So the number of the first error is kept here.
struct Source {
    file: SharedFile,
    failed: Arc<OnceLock<i32>>,
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(buf);
        if let Some(n) = read.as_ref().err().and_then(io::Error::raw_os_error) {
            let _ = self.failed.set(n);
        }
        read
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl Document {
    fn open(file: File) -> Result<Self> {
        let (pdfium, _lock) = pdfium()?;
        let open = Mutex::new(Some(load(pdfium, &file)?));
        Ok(Self { file, open })
    }

    fn with<T>(&self, f: impl FnOnce(&PdfPages<'static>) -> Result<T>) -> Result<T> {
        let _lock = lock();
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        f(open.as_ref().expect("only closed when dropped").pages())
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
    fn image(&self, page: usize, cancel: &Cancel) -> Option<(&Objects, PageImage)> {
        let (objects, entries) = self.entries(page)?;
        Some((objects, images::page_image(objects, &entries, cancel)?))
    }

    /// `None` when only PDFium can show the page as it should be.
    fn embedded(&self, page: usize, cancel: &Cancel) -> Result<Option<PageData>> {
        let Some((objects, image)) = self.image(page, cancel) else { return Ok(None) };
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
                check_size(w, h)?;
                let pixels = w as u64 * h as u64;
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
        let (w, h) = within_limits(target);
        let bgrx = drawer::draw(&self.document.file, page, (w, h), cancel)?;
        if bgrx.as_chunks::<4>().0.iter().any(|p| is_coloured([p[2], p[1], p[0]])) {
            let data = bgrx.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
            return Ok(Pixels { w, h, channels: 3, data });
        }
        Ok(Pixels { w, h, channels: 1, data: bgrx.as_chunks::<4>().0.iter().map(|p| p[1]).collect() })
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
        match self.embedded(page, cancel)? {
            Some(data) => Ok(data),
            None => self.draw(page, target, cancel).map(PageData::Pixels),
        }
    }

    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
        if page >= self.names.len() {
            return Err(Error::NoSuchPage);
        }
        if let Some((_, PageImage { w, h, .. })) = self.image(page, cancel) {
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
    fn a_failing_disk_does_not_look_like_a_damaged_file() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "%PDF-1.7\n".repeat(200)).unwrap();
        let open = |options: &std::fs::OpenOptions| {
            Document::open(options.open(file.path()).unwrap()).err().unwrap()
        };
        // A file that is open only for writing gives an error for each read.
        assert!(open(File::options().append(true)).is_temporary());
        assert!(!open(File::options().read(true)).is_temporary());
    }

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
