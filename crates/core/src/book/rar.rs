use std::{
    collections::VecDeque,
    io,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

use rars::{
    Archive as Volume, ArchiveReadOptions, ArchiveReader, ErrorKind, ExtractionErrorAction, ReadCancellation,
    VolumeMembers, filename::decoded_name,
};

use super::{
    archive::{Archive, ArchiveBook, Entry},
    *,
};

/// Limits for the list of files, which is kept in memory.
const MAX_HEADERS: u64 = 1 << 20;
const MAX_HEADER_BYTES: u64 = 64 << 20;
const MAX_VOLUMES: usize = 10_000;
/// Unpacking needs this much memory at most. RAR itself uses 32 MB unless told otherwise.
const MAX_DICTIONARY_BYTES: u64 = 1 << 30;

impl From<rars::Error> for Error {
    fn from(e: rars::Error) -> Self {
        if let rars::Error::Io(io) = e.root_cause()
            && let Some(n) = io.source().downcast_ref::<io::Error>().and_then(io::Error::raw_os_error)
        {
            return io::Error::from_raw_os_error(n).into();
        }
        match e.kind() {
            ErrorKind::PasswordRequired | ErrorKind::BadPassword => Self::Encrypted,
            ErrorKind::Cancelled => Self::Cancelled,
            _ => Self::broken(e),
        }
    }
}

fn open_volume(path: &Path) -> Result<Volume> {
    let limits =
        ArchiveReadOptions::new().with_max_header_count(MAX_HEADERS).with_max_header_bytes(MAX_HEADER_BYTES);
    Ok(ArchiveReader::read_path_with_options(path, limits)?)
}

/// The volumes after the first one.
fn later_volumes(path: &Path, first: &Volume) -> Result<Vec<Volume>> {
    let mut volumes: Vec<Volume> = Vec::new();
    loop {
        let last = volumes.last().unwrap_or(first);
        let goes_on = last.member_refs().last().is_some_and(|m| m.is_split_after());
        // Old volumes do not say whether another one follows.
        let must_exist = goes_on || last.has_next_volume() == Some(true);
        if !must_exist && last.has_next_volume() == Some(false) {
            return Ok(volumes);
        }
        let next = first.volume_path(path, volumes.len() + 1).filter(|p| p.exists());
        let Some(next) = next.filter(|_| volumes.len() < MAX_VOLUMES) else {
            if must_exist {
                return Err(Error::Broken(format!("part {} of the archive is missing", volumes.len() + 2)));
            }
            return Ok(volumes);
        };
        volumes.push(open_volume(&next)?);
    }
}

/// The other files of a book in several volumes. Also finds those after a missing one.
pub fn other_volumes(first: &Path) -> Vec<PathBuf> {
    let Ok(volume) = open_volume(first) else { return vec![] };
    if !volume.is_volume() {
        return vec![];
    }
    let names = (1..MAX_VOLUMES).map_while(|n| volume.volume_path(first, n));
    names.filter(|p| p != first && p.symlink_metadata().is_ok()).collect()
}

pub fn open(path: &Path, options: &OpenOptions) -> Result<Arc<dyn PageSource>> {
    let first = open_volume(path)?;
    let goes_on = first.member_refs().next().is_some_and(|m| m.is_split_before());
    if goes_on || first.is_first_volume() == Some(false) {
        // The first part opens the whole book.
        return Err(Error::NotABook);
    }
    let encoding = first.detect_legacy_name_encoding();
    // They may still be on their way, and the scan notices only changes of the first file.
    let mut volumes = later_volumes(path, &first).map_err(|e| Error::Incomplete(e.to_string()))?;
    volumes.insert(0, first);
    let mut members = VolumeMembers::new();
    volumes.iter().try_for_each(|v| members.push(v))?;
    let members = members.finish()?;

    let solid = volumes[0].is_solid();
    let mut unpacked = 0u64;
    let mut entries = Vec::with_capacity(members.len());
    for m in &members {
        let is_file = m.meta.has_payload() && !m.meta.is_redirection;
        let name = decoded_name(&m.meta.name, m.name_is_unicode(), encoding);
        let name = name.map_or_else(|_| m.meta.name_lossy(), |n| String::from_utf8_lossy(&n).into_owned());
        let before = if solid { unpacked } else { 0 };
        unpacked = unpacked.saturating_add(m.meta.unpacked_size);
        entries.push(Entry {
            name: if is_file { name.replace('\\', "/") } else { String::new() },
            size: m.meta.unpacked_size,
            before,
            encrypted: m.meta.is_encrypted,
        });
    }
    let files = members.into_iter().map(|m| (m.meta.name, m.meta.unpacked_size)).collect();
    Ok(Arc::new(ArchiveBook::new(Rar { volumes, files }, entries, options)?))
}

struct Rar {
    volumes: Vec<Volume>,
    /// Stored name and unpacked size of each entry.
    files: Vec<(Vec<u8>, u64)>,
}

fn reading(cancel: &ReadCancellation) -> ArchiveReadOptions<'_> {
    ArchiveReadOptions::new().with_max_rar50_dictionary_bytes(MAX_DICTIONARY_BYTES).with_cancellation(cancel)
}

impl Archive for Rar {
    fn read<T>(
        &self,
        entry: usize,
        cancel: &Cancel,
        f: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
    ) -> Result<T> {
        if self.files[entry].1 > MAX_PAGE_BYTES {
            return Err(Error::TooLarge("page file"));
        }
        let cancel = ReadCancellation::from(cancel.flag());
        // The reader already prepares several pages at once.
        let options = reading(&cancel).with_threads(1);
        let read = match &self.volumes[..] {
            [only] => only.read_members_at_with_options(&[entry], options),
            all => rars::read_volume_members_at_with_options(all, &[entry], options),
        };
        let bytes = read?.pop().flatten().ok_or(Error::Broken("the archive ends early".into()))?;
        f(&mut &bytes[..], bytes.len() as u64)
    }

    fn unpack(
        &self,
        pages: &[Option<usize>],
        cancel: &Cancel,
        each: &mut dyn FnMut(usize, Result<Vec<u8>>),
    ) -> Result<()> {
        let cancel = ReadCancellation::from(cancel.flag());
        let done = Done::default();
        let mut deliver = || {
            while let Some((page, bytes)) = done.next() {
                each(page, bytes);
            }
        };
        // Links are not unpacked, but they are in the list.
        let find = |from: usize, name: &[u8]| {
            from + self.files[from..].iter().position(|f| f.0 == name).unwrap_or(0)
        };
        let next = AtomicUsize::new(0);
        let failed = |member: &rars::ArchiveMember, e: &rars::Error| {
            if e.kind() == ErrorKind::Cancelled {
                return Ok(ExtractionErrorAction::Abort);
            }
            let opened = next.load(Relaxed).saturating_sub(1);
            let entry = find(opened, &member.meta.name);
            next.store(entry + 1, Relaxed);
            // The error of a page that is too large is already there.
            if let Some(Some(page)) = pages.get(entry)
                && self.files[entry].1 <= MAX_PAGE_BYTES
            {
                done.add(*page, Err(e.clone().into()));
            }
            Ok(ExtractionErrorAction::Continue)
        };
        let options = reading(&cancel).with_member_error_handler(&failed);
        let mut is_finished = false;
        let result = rars::extract_volumes_to_with_options(&self.volumes, options, |meta| {
            deliver();
            let entry = find(next.load(Relaxed), &meta.name);
            next.store(entry + 1, Relaxed);
            match pages.get(entry) {
                None => {
                    is_finished = true;
                    Err(rars::Error::Cancelled)
                }
                Some(Some(page)) if self.files[entry].1 > MAX_PAGE_BYTES => {
                    done.add(*page, Err(Error::TooLarge("page file")));
                    Ok(Box::new(io::sink()))
                }
                Some(Some(page)) => {
                    Ok(Box::new(PageFile { page: *page, bytes: Vec::new(), done: done.clone() }))
                }
                Some(None) => Ok(Box::new(io::sink())),
            }
        });
        deliver();
        if is_finished { Ok(()) } else { Ok(result?) }
    }
}

type Page = (usize, Result<Vec<u8>>);

#[derive(Clone, Default)]
struct Done(Arc<Mutex<VecDeque<Page>>>);

impl Done {
    fn add(&self, page: usize, bytes: Result<Vec<u8>>) {
        self.0.lock().unwrap().push_back((page, bytes));
    }

    fn next(&self) -> Option<Page> {
        self.0.lock().unwrap().pop_front()
    }
}

struct PageFile {
    page: usize,
    bytes: Vec<u8>,
    done: Done,
}

impl io::Write for PageFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    /// Called once, when the whole file is there and its checksum is right.
    fn flush(&mut self) -> io::Result<()> {
        self.done.add(self.page, Ok(std::mem::take(&mut self.bytes)));
        Ok(())
    }
}
