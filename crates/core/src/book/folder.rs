use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use super::*;

/// The images directly inside a folder. Folders below it are books of their own.
pub struct FolderBook {
    path: PathBuf,
    names: Vec<String>,
}

impl FolderBook {
    pub fn open(path: &Path) -> Result<Self> {
        let mut names: Vec<String> = fs::read_dir(path)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| is_page_name(n))
            .collect();
        if names.is_empty() {
            return Err(Error::NotABook);
        }
        names.sort_by_cached_key(|n| natural_key(n));
        Ok(Self { path: path.into(), names })
    }

    fn file(&self, page: usize) -> Result<File> {
        Ok(File::open(self.path.join(self.names.get(page).ok_or(Error::NoSuchPage)?))?)
    }
}

impl PageSource for FolderBook {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, _: (u32, u32), _: &Cancel) -> Result<PageData> {
        let f = self.file(page)?;
        let len = f.metadata()?.len();
        read_limited(f, len).map(PageData::Encoded)
    }

    fn size(&self, page: usize, _: &Cancel) -> Result<PageSize> {
        size_from(self.file(page)?)
    }

    fn comic_info(&self) -> Option<Vec<u8>> {
        let path = self.path.join("ComicInfo.xml");
        // Reading a pipe would wait for ever.
        if !path.is_file() {
            return None;
        }
        read_info(File::open(path).ok()?).ok()
    }
}
