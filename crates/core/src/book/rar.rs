use super::*;

pub fn open(_path: &Path, _options: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    Err(Error::Unsupported("RAR".into()))
}
