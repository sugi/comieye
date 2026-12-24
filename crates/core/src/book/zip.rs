use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    sync::Arc,
};

use ::zip::{ZipArchive, result::ZipError};

use super::*;

/// A file that many readers can use at once, each with its own position.
#[derive(Clone)]
struct SharedFile {
    file: Arc<File>,
    len: u64,
    pos: u64,
}

impl Read for SharedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read_at(buf, self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for SharedFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

pub struct ZipBook {
    archive: ZipArchive<SharedFile>,
    names: Vec<String>,
    index: Vec<usize>,
}

fn error(e: ZipError) -> Error {
    match e {
        ZipError::Io(e) => e.into(),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => Error::Encrypted,
        ZipError::UnsupportedArchive(what) => Error::Unsupported(what.into()),
        e => Error::broken(e),
    }
}

impl ZipBook {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let archive = ZipArchive::new(SharedFile { file: Arc::new(file), len, pos: 0 }).map_err(error)?;
        let mut pages: Vec<(String, usize)> = (0..archive.len())
            .filter_map(|i| Some((archive.name_for_index(i)?.ok()?.into_owned(), i)))
            .filter(|(n, _)| is_page_name(n))
            .collect();
        if pages.is_empty() {
            return Err(Error::NotABook);
        }
        pages.sort_by(|a, b| natural_cmp(&a.0, &b.0));
        let (names, index) = pages.into_iter().unzip();
        Ok(Self { archive, names, index })
    }

    fn entry<T>(&self, page: usize, read: impl FnOnce(&mut dyn Read, u64) -> Result<T>) -> Result<T> {
        let mut archive = self.archive.clone();
        let index = *self.index.get(page).ok_or(Error::NoSuchPage)?;
        let mut entry = archive.by_index(index).map_err(error)?;
        let size = entry.size();
        read(&mut entry, size)
    }
}

impl PageSource for ZipBook {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, _: (u32, u32), _: &Cancel) -> Result<PageData> {
        self.entry(page, |r, size| read_limited(r, size).map(PageData::Encoded))
    }

    fn size(&self, page: usize, _: &Cancel) -> Result<PageSize> {
        self.entry(page, |r, _| size_from(r))
    }

    fn comic_info(&self) -> Option<Vec<u8>> {
        let mut archive = self.archive.clone();
        let index = (0..archive.len()).find(|&i| {
            let Some(Ok(name)) = archive.name_for_index(i) else { return false };
            name.rsplit('/').next().is_some_and(|f| f.eq_ignore_ascii_case("ComicInfo.xml"))
        })?;
        let entry = archive.by_index(index).ok()?;
        let size = entry.size();
        read_limited(entry, size).ok()
    }
}
