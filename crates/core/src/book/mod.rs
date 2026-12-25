//! A book is an ordered list of pages, whatever its container.

mod archive;
mod folder;
mod names;
mod pdf;
mod rar;
mod sevenz;
mod shared_file;
mod temp;
mod zip;

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

pub use names::is_page_name;
use names::natural_key;
pub use pdf::drawer;
pub use temp::{remove_leftovers, remove_own};

use crate::{
    Error, Result,
    error::Cancel,
    image::{self, Pixels},
};

/// Largest unpacked size of one page file.
pub const MAX_PAGE_BYTES: u64 = 256 << 20;
/// Longest `ComicInfo.xml`. The parsed text needs many times its size.
const MAX_INFO_BYTES: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PageSize {
    Pixels {
        w: u32,
        h: u32,
    },
    /// Has no pixels of its own, such as PDF text. The size is the one used for "original size".
    Scalable {
        w: u32,
        h: u32,
    },
    Broken,
}

pub enum PageData {
    Encoded(Vec<u8>),
    Pixels(Pixels),
}

impl PageData {
    pub fn into_pixels(self) -> Result<Pixels> {
        match self {
            Self::Pixels(p) => Ok(p),
            Self::Encoded(bytes) => image::decode(&bytes),
        }
    }
}

/// One kind of container. Calls may come from several threads at once.
pub trait PageSource: Send + Sync {
    /// Page names in reading order.
    fn names(&self) -> &[String];

    /// `target` is the size the page will be shown at. Only sources that draw pages themselves use it.
    /// Blocks while the page is still being unpacked.
    fn read(&self, page: usize, target: (u32, u32), cancel: &Cancel) -> Result<PageData>;

    /// Blocks while the page is still being unpacked.
    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize>;

    /// Contents of `ComicInfo.xml`.
    fn comic_info(&self) -> Option<Vec<u8>> {
        None
    }

    /// Pages become available one after another, so sizes are read in order by a single thread.
    fn is_sequential(&self) -> bool {
        false
    }
}

/// What a source may need besides the book itself.
#[derive(Clone)]
pub struct OpenOptions {
    /// Solid archives are unpacked to a new folder in here.
    pub temp: PathBuf,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self { temp: std::env::temp_dir().join("comieye") }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Zip,
    Rar,
    SevenZ,
    Pdf,
}

/// Decided by content, not by file extension.
pub fn kind(path: &Path) -> Result<Kind> {
    if path.is_dir() {
        return Ok(Kind::Folder);
    }
    let mut head = Vec::new();
    File::open(path)?.take(1024).read_to_end(&mut head)?;
    match &head[..] {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Ok(Kind::Zip),
        [b'R', b'a', b'r', b'!', 0x1a, 7, ..] => Ok(Kind::Rar),
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => Ok(Kind::SevenZ),
        h if h.windows(5).any(|w| w == b"%PDF-") => Ok(Kind::Pdf),
        _ => Err(Error::NotABook),
    }
}

/// The files that belong to a book besides `path` itself.
pub fn other_files(path: &Path) -> Vec<PathBuf> {
    let find = || Ok(if kind(path)? == Kind::Rar { rar::other_volumes(path) } else { vec![] });
    archive::guarded(find).unwrap_or_default()
}

pub fn open_source(path: &Path, options: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    archive::guarded(|| -> Result<Arc<dyn PageSource>> {
        match kind(path)? {
            Kind::Folder => Ok(Arc::new(folder::FolderBook::open(path)?)),
            Kind::Zip => Ok(Arc::new(zip::ZipBook::open(path)?)),
            Kind::Rar => rar::open(path, options),
            Kind::SevenZ => sevenz::open(path, options),
            Kind::Pdf => pdf::open(path, options),
        }
    })
}

/// An open book. Page sizes are filled in by background threads.
pub struct Book {
    source: Arc<dyn PageSource>,
    sizes: Arc<Sizes>,
    closed: Cancel,
}

struct Sizes {
    known: Mutex<Vec<Option<PageSize>>>,
    changed: Condvar,
}

impl Book {
    pub fn open(path: &Path, options: &OpenOptions) -> Result<Self> {
        Ok(Self::new(open_source(path, options)?, None, |_| {}))
    }

    /// `sizes` are the ones stored at an earlier opening. Without them, `measured` gets the sizes once all are known.
    pub fn new(
        source: Arc<dyn PageSource>,
        sizes: Option<Vec<PageSize>>,
        measured: impl FnOnce(Vec<PageSize>) + Send + 'static,
    ) -> Self {
        let count = source.names().len();
        let stored = sizes.filter(|s| s.len() == count);
        let missing = stored.is_none();
        let known = stored.map_or_else(|| vec![None; count], |s| s.into_iter().map(Some).collect());
        let book = Self {
            source,
            sizes: Arc::new(Sizes { known: Mutex::new(known), changed: Condvar::new() }),
            closed: Cancel::default(),
        };
        if missing {
            book.read_sizes(measured);
        }
        book
    }

    fn read_sizes(&self, measured: impl FnOnce(Vec<PageSize>) + Send + 'static) {
        let measured = Arc::new(Mutex::new(Some(measured)));
        let count = self.len();
        let threads = if self.source.is_sequential() { 1 } else { count.min(8) };
        for t in 0..threads {
            let (source, sizes, closed) = (self.source.clone(), self.sizes.clone(), self.closed.clone());
            let measured = measured.clone();
            std::thread::spawn(move || {
                for page in (t..count).step_by(threads) {
                    if closed.is_cancelled() {
                        return;
                    }
                    let size = source.size(page, &closed).unwrap_or(PageSize::Broken);
                    let mut known = sizes.known.lock().unwrap();
                    known[page] = Some(size);
                    let all: Option<Vec<PageSize>> = known.iter().copied().collect();
                    drop(known);
                    sizes.changed.notify_all();
                    // A size that failed because the book was closed is not a result.
                    if let Some(all) = all.filter(|_| !closed.is_cancelled())
                        && let Some(f) = measured.lock().unwrap().take()
                    {
                        f(all);
                    }
                }
            });
        }
    }

    pub fn len(&self) -> usize {
        self.source.names().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn names(&self) -> &[String] {
        self.source.names()
    }

    pub fn source(&self) -> &dyn PageSource {
        &*self.source
    }

    /// Runs work that outlasts a request in a thread of its own. Closing the book cancels it.
    pub fn in_background(&self, work: impl FnOnce(&dyn PageSource, &Cancel) + Send + 'static) {
        let (source, closed) = (self.source.clone(), self.closed.clone());
        std::thread::spawn(move || work(&*source, &closed));
    }

    /// Sizes of the first pages, up to the first one that is not known yet.
    pub fn known_sizes(&self) -> Vec<PageSize> {
        self.sizes.known.lock().unwrap().iter().map_while(|s| *s).collect()
    }

    /// Waits until the sizes of at least the first `count` pages are known.
    pub fn wait_for_sizes(&self, count: usize, cancel: &Cancel) -> Result<Vec<PageSize>> {
        let count = count.min(self.len());
        let mut known = self.sizes.known.lock().unwrap();
        loop {
            let first: Vec<PageSize> = known.iter().map_while(|s| *s).collect();
            if first.len() >= count {
                return Ok(first);
            }
            cancel.check()?;
            self.closed.check()?;
            known = self.sizes.changed.wait_timeout(known, Duration::from_millis(50)).unwrap().0;
        }
    }

    pub fn pixels(&self, page: usize, target: (u32, u32), cancel: &Cancel) -> Result<Pixels> {
        cancel.check()?;
        let data = self.source.read(page, target, cancel)?;
        cancel.check()?;
        data.into_pixels()
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        self.closed.cancel();
    }
}

/// Whatever size the container claims.
fn read_limited(r: impl Read, claimed: u64) -> Result<Vec<u8>> {
    read_at_most(MAX_PAGE_BYTES, "page file", r, claimed)
}

/// Reads `ComicInfo.xml`.
fn read_info(r: impl Read) -> Result<Vec<u8>> {
    read_at_most(MAX_INFO_BYTES, "ComicInfo.xml", r, 0)
}

fn read_at_most(limit: u64, what: &'static str, r: impl Read, claimed: u64) -> Result<Vec<u8>> {
    if claimed > limit {
        return Err(Error::TooLarge(what));
    }
    let mut out = Vec::with_capacity(claimed.min(16 << 20) as usize);
    r.take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit { Err(Error::TooLarge(what)) } else { Ok(out) }
}

/// Reads only as much of an image as its size needs.
fn size_from(mut r: impl Read) -> Result<PageSize> {
    let mut head = Vec::new();
    let mut step = 64 << 10;
    loop {
        let read = r.by_ref().take(step).read_to_end(&mut head)?;
        match image::size(&head) {
            Ok((w, h)) => return Ok(PageSize::Pixels { w, h }),
            Err(e) if read == 0 || head.len() as u64 > MAX_PAGE_BYTES => return Err(e),
            Err(_) => step = head.len() as u64,
        }
    }
}
