use std::sync::PoisonError;

use unrar::{
    VolumeInfo,
    error::{Code, UnrarError},
};

use super::{
    archive::{Archive, ArchiveBook, Entry},
    *,
};

impl From<UnrarError> for Error {
    fn from(e: UnrarError) -> Self {
        match e.code {
            Code::MissingPassword | Code::BadPassword => Self::Encrypted,
            _ => Self::broken(e),
        }
    }
}

/// UnRAR keeps one error state for the whole process, so everything that uses it runs in here, one at a time.
/// That includes closing an archive.
fn unrar<T>(call: impl FnOnce() -> Result<T>) -> Result<T> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    call()
}

fn ended() -> Error {
    Error::Broken("the archive ends early".into())
}

pub fn open(path: &Path, options: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    let (solid, files) = unrar(|| {
        // The plain list mode calls itself for each continued file in a row, until the stack is full.
        let archive = unrar::Archive::new(path).open_for_listing_split()?;
        if archive.volume_info() == VolumeInfo::Subsequent {
            // The first part opens the whole book.
            return Err(Error::NotABook);
        }
        let solid = archive.is_solid();
        let files = archive.filter(|f| !f.as_ref().is_ok_and(|f| f.is_split_before()));
        Ok((solid, files.collect::<Result<Vec<_>, _>>()?))
    })?;
    let mut unpacked = 0u64;
    let mut entries = Vec::with_capacity(files.len());
    for f in files {
        let name = if f.is_file() { f.filename.to_string_lossy().into_owned() } else { String::new() };
        let before = if solid { unpacked } else { 0 };
        unpacked = unpacked.saturating_add(f.unpacked_size);
        entries.push(Entry { name, size: f.unpacked_size, before, encrypted: f.is_encrypted() });
    }
    Ok(Arc::new(ArchiveBook::new(Rar(path.into()), entries, options)?))
}

struct Rar(PathBuf);

type AtFile = unrar::OpenArchive<unrar::Process, unrar::CursorBeforeFile>;

/// The next file as the list counts them. When a file that spans volumes was skipped, UnRAR shows the rest of it
/// as another file at the start of the next volume.
fn next_file(mut archive: unrar::OpenArchive<unrar::Process, unrar::CursorBeforeHeader>) -> Result<AtFile> {
    loop {
        let file = archive.read_header()?.ok_or_else(ended)?;
        if !file.entry().is_split_before() {
            return Ok(file);
        }
        archive = file.skip()?;
    }
}

impl Archive for Rar {
    fn read<T>(
        &self,
        entry: usize,
        cancel: &Cancel,
        f: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
    ) -> Result<T> {
        let bytes = unrar(|| {
            cancel.check()?;
            let mut archive = unrar::Archive::new(&self.0).open_for_processing()?;
            for _ in 0..entry {
                archive = next_file(archive)?.skip()?;
            }
            let file = next_file(archive)?;
            if file.entry().unpacked_size > MAX_PAGE_BYTES {
                return Err(Error::TooLarge("page file"));
            }
            Ok(file.read()?.0)
        })?;
        f(&mut &bytes[..], bytes.len() as u64)
    }

    fn unpack(
        &self,
        pages: &[Option<usize>],
        cancel: &Cancel,
        each: &mut dyn FnMut(usize, Result<Vec<u8>>),
    ) -> Result<()> {
        let mut archive = unrar(|| Ok(unrar::Archive::new(&self.0).open_for_processing()?))?;
        for page in pages {
            let bytes;
            (bytes, archive) = unrar(move || {
                cancel.check()?;
                let file = next_file(archive)?;
                if page.is_none() {
                    return Ok((None, file.skip()?));
                }
                if file.entry().unpacked_size > MAX_PAGE_BYTES {
                    return Ok((Some(Err(Error::TooLarge("page file"))), file.skip()?));
                }
                let (bytes, archive) = file.read()?;
                Ok((Some(Ok(bytes)), archive))
            })?;
            if let (Some(page), Some(bytes)) = (*page, bytes) {
                each(page, bytes);
            }
        }
        unrar(|| {
            drop(archive);
            Ok(())
        })
    }
}
