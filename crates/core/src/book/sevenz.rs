use std::io::{self, Seek, SeekFrom};

use sevenz_rust2::{BlockDecoder, Password};

use super::{
    archive::{Archive, ArchiveBook, Entry},
    shared_file::SharedFile,
    *,
};

/// Most memory for the dictionary of an archive.
const MAX_MEMORY_KB: usize = 1 << 20;

impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Self {
        use sevenz_rust2::Error::*;
        match e {
            PasswordRequired | MaybeBadPassword(_) => Self::Encrypted,
            MaxMemLimited { .. } => Self::TooLarge("dictionary of the archive"),
            UnsupportedCompressionMethod(m) => Self::Unsupported(m),
            Unsupported(m) => Self::Unsupported(m.into()),
            Io(e, _) if e.raw_os_error().is_some() => e.into(),
            e => Self::broken(e),
        }
    }
}

pub fn open(path: &Path, options: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    let mut file = SharedFile::open(path)?;
    let archive =
        sevenz_rust2::Archive::read_with_memory_limit(&mut file, &Password::empty(), MAX_MEMORY_KB)?;
    let mut entries = Vec::with_capacity(archive.files.len());
    let (mut block, mut unpacked) = (None, 0u64);
    for (i, f) in archive.files.iter().enumerate() {
        let its_block = archive.stream_map.file_block_index.get(i).copied().flatten();
        if its_block != block {
            (block, unpacked) = (its_block, 0);
        }
        let name = if f.is_directory { String::new() } else { f.name.clone() };
        let encrypted = archive.is_file_encrypted(i);
        entries.push(Entry { name, size: f.size, before: unpacked, encrypted });
        unpacked = unpacked.saturating_add(f.size);
    }
    Ok(Arc::new(ArchiveBook::new(SevenZ { archive, file }, entries, options)?))
}

/// The packed data. Fails once the work is cancelled, because the decoder cannot be stopped otherwise.
struct Source<'a> {
    file: SharedFile,
    cancel: &'a Cancel,
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.cancel.check().map_err(io::Error::other)?;
        self.file.read(buf)
    }
}

impl Seek for Source<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

struct SevenZ {
    archive: sevenz_rust2::Archive,
    file: SharedFile,
}

impl SevenZ {
    /// Calls `each` with the number and the contents of the files of one block, as long as it returns true.
    fn block(
        &self,
        block: usize,
        cancel: &Cancel,
        each: &mut dyn FnMut(usize, &mut dyn Read) -> bool,
    ) -> Result<()> {
        let mut source = Source { file: self.file.clone(), cancel };
        let mut i = self.archive.stream_map.block_first_file_index[block];
        let result = BlockDecoder::new(1, block, &self.archive, &Password::empty(), &mut source)
            .for_each_entries(&mut |_, r| {
                i += 1;
                Ok(each(i - 1, r))
            });
        cancel.check()?;
        Ok(result.map(drop)?)
    }
}

impl Archive for SevenZ {
    fn read<T>(
        &self,
        entry: usize,
        cancel: &Cancel,
        f: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
    ) -> Result<T> {
        let Some(block) = self.archive.stream_map.file_block_index[entry] else {
            return f(&mut io::empty(), 0);
        };
        let (mut f, mut out) = (Some(f), None);
        self.block(block, cancel, &mut |i, r| {
            if i == entry {
                out = f.take().map(|f| f(r, self.archive.files[entry].size));
            }
            i < entry
        })?;
        out.unwrap_or_else(|| Err(Error::Broken("the archive ends early".into())))
    }

    fn unpack(
        &self,
        pages: &[Option<usize>],
        cancel: &Cancel,
        each: &mut dyn FnMut(usize, Result<Vec<u8>>),
    ) -> Result<()> {
        let mut result = Ok(());
        for (block, &first) in self.archive.stream_map.block_first_file_index.iter().enumerate() {
            let in_block = |i: &usize| self.archive.stream_map.file_block_index[*i] == Some(block);
            let Some(last) = (first..pages.len()).rev().find(|i| pages[*i].is_some() && in_block(i)) else {
                continue;
            };
            let unpacked = self.block(block, cancel, &mut |i, r| {
                if let Some(page) = pages[i] {
                    each(page, read_limited(r, self.archive.files[i].size));
                }
                i < last
            });
            cancel.check()?;
            // The other blocks can still be good.
            result = result.and(unpacked);
        }
        result
    }
}
