use std::io::Read;

use ::zip::{ZipArchive, result::ZipError};

use super::{shared_file::SharedFile, *};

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
        let archive = ZipArchive::new(SharedFile::open(path)?).map_err(error)?;
        let mut pages: Vec<(String, usize)> = (0..archive.len())
            .filter_map(|i| Some((archive.name_for_index(i)?.ok()?.into_owned(), i)))
            .filter(|(n, _)| is_page_name(n))
            .collect();
        if pages.is_empty() {
            return Err(Error::NotABook);
        }
        if pages.iter().any(|(_, i)| archive.by_index_data(*i).is_ok_and(|e| e.encrypted())) {
            return Err(Error::Encrypted);
        }
        pages.sort_by_cached_key(|(name, _)| natural_key(name));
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
        read_info(archive.by_index(index).ok()?).ok()
    }
}
