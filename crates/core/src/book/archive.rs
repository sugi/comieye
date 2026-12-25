//! What RAR and 7z have in common. In a solid archive a file can be unpacked only after all files before it.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    thread,
};

use super::{temp::TempFolder, *};

/// Largest unpacked size of one solid archive, with files that are not pages.
const MAX_UNPACKED_BYTES: u64 = 8 << 30;
/// The scan reads `ComicInfo.xml` only when it needs to unpack no more than this. Otherwise a scan would unpack
/// whole books.
const MAX_FOR_INFO: u64 = 32 << 20;

/// One file, in stored order.
pub struct Entry {
    /// Empty for a folder.
    pub name: String,
    /// The most that the archive will unpack for it.
    pub size: u64,
    /// Bytes that must be unpacked before it.
    pub before: u64,
    pub encrypted: bool,
}

pub trait Archive: Send + Sync + 'static {
    /// `f` gets the contents of one entry and their size. Unpacks everything before the entry if it must.
    fn read<T>(
        &self,
        entry: usize,
        cancel: &Cancel,
        f: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
    ) -> Result<T>;

    /// Goes through the entries in stored order. `pages` has the page number of each entry that is a page, and
    /// `each` gets that number with the contents or the error.
    fn unpack(
        &self,
        pages: &[Option<usize>],
        cancel: &Cancel,
        each: &mut dyn FnMut(usize, Result<Vec<u8>>),
    ) -> Result<()>;
}

/// The libraries can panic on a damaged archive. That must cost no more than one page or book.
pub fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Error::Unsupported("this archive".into())))
}

pub struct ArchiveBook<A> {
    archive: Arc<A>,
    names: Vec<String>,
    /// The entry of each page.
    entries: Vec<usize>,
    info: Option<usize>,
    solid: Option<Unpacking>,
}

impl<A: Archive> ArchiveBook<A> {
    pub fn new(archive: A, entries: Vec<Entry>, options: &OpenOptions) -> Result<Self> {
        let mut pages: Vec<usize> = (0..entries.len()).filter(|&i| is_page_name(&entries[i].name)).collect();
        if pages.is_empty() {
            return Err(Error::NotABook);
        }
        if pages.iter().any(|&i| entries[i].encrypted) {
            return Err(Error::Encrypted);
        }
        pages.sort_by_cached_key(|&i| natural_key(&entries[i].name));
        let info = entries.iter().position(|e| {
            let file = e.name.rsplit(['/', '\\']).next();
            file.is_some_and(|f| f.eq_ignore_ascii_case("ComicInfo.xml"))
                && e.before.saturating_add(e.size) <= MAX_FOR_INFO
        });
        let is_solid = pages.iter().any(|&i| entries[i].before > 0);
        Ok(Self {
            archive: Arc::new(archive),
            names: pages.iter().map(|&i| entries[i].name.clone()).collect(),
            solid: is_solid.then(|| Unpacking::new(&entries, &pages, options.temp.clone())),
            entries: pages,
            info,
        })
    }

    fn page<T>(
        &self,
        page: usize,
        cancel: &Cancel,
        f: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
    ) -> Result<T> {
        let entry = *self.entries.get(page).ok_or(Error::NoSuchPage)?;
        match &self.solid {
            None => guarded(|| self.archive.read(entry, cancel, f)),
            Some(u) => {
                let mut file = File::open(u.wait(&self.archive, page, cancel)?)?;
                let size = file.metadata()?.len();
                f(&mut file, size)
            }
        }
    }
}

impl<A: Archive> PageSource for ArchiveBook<A> {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn read(&self, page: usize, _: (u32, u32), cancel: &Cancel) -> Result<PageData> {
        self.page(page, cancel, |r, size| read_limited(r, size).map(PageData::Encoded))
    }

    fn size(&self, page: usize, cancel: &Cancel) -> Result<PageSize> {
        self.page(page, cancel, |r, _| size_from(r))
    }

    fn comic_info(&self) -> Option<Vec<u8>> {
        let entry = self.info?;
        guarded(|| self.archive.read(entry, &Cancel::default(), |r, _| read_info(r))).ok()
    }

    fn is_sequential(&self) -> bool {
        self.solid.is_some()
    }
}

/// Unpacks a solid archive in the background. Starts with the first request, because a scan opens books only to
/// list them. Ends when it is dropped.
struct Unpacking {
    temp: PathBuf,
    /// The page number of each entry.
    order: Arc<[Option<usize>]>,
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    closed: Cancel,
}

struct State {
    folder: Option<Arc<TempFolder>>,
    /// `None` until the page is unpacked or has failed.
    pages: Vec<Option<Result<(), Failure>>>,
}

/// Kept as text, because every later request for the page gets the error again.
type Failure = (fn(String) -> Error, String);

fn failure(e: Error) -> Failure {
    match e {
        Error::Broken(m) => (Error::Broken, m),
        e if e.is_temporary() => (Error::Incomplete, e.to_string()),
        e => (Error::Broken, e.to_string()),
    }
}

impl Unpacking {
    fn new(entries: &[Entry], pages: &[usize], temp: PathBuf) -> Self {
        let mut total = 0u64;
        let within = |e: &&Entry| {
            total = total.saturating_add(e.size);
            total <= MAX_UNPACKED_BYTES
        };
        let mut order = vec![None; entries.iter().take_while(within).count()];
        let mut state = vec![None; pages.len()];
        for (page, &entry) in pages.iter().enumerate() {
            match order.get_mut(entry) {
                Some(o) => *o = Some(page),
                None => state[page] = Some(Err(failure(Error::TooLarge("unpacked book")))),
            }
        }
        order.truncate(order.iter().rposition(Option::is_some).map_or(0, |last| last + 1));
        let state = Mutex::new(State { folder: None, pages: state });
        let shared = Shared { state, changed: Condvar::new(), closed: Cancel::default() };
        Self { temp, order: order.into(), shared: Arc::new(shared) }
    }

    /// Gives the unpacked file of a page, once it is there.
    fn wait<A: Archive>(&self, archive: &Arc<A>, page: usize, cancel: &Cancel) -> Result<PathBuf> {
        let mut state = self.shared.state.lock().unwrap();
        let folder = match &state.folder {
            Some(f) => f.clone(),
            None => {
                let folder = Arc::new(TempFolder::new(&self.temp)?);
                let (archive, order, shared) = (archive.clone(), self.order.clone(), self.shared.clone());
                let f = folder.clone();
                thread::spawn(move || shared.unpack(&*archive, &order, &f));
                state.folder.insert(folder).clone()
            }
        };
        loop {
            match &state.pages[page] {
                Some(Ok(())) => return Ok(folder.file(page)),
                Some(Err((error, why))) => return Err(error(why.clone())),
                None => cancel.check()?,
            }
            state = self.shared.changed.wait_timeout(state, Duration::from_millis(50)).unwrap().0;
        }
    }
}

impl Drop for Unpacking {
    fn drop(&mut self) {
        self.shared.closed.cancel();
    }
}

impl Shared {
    fn unpack(&self, archive: &impl Archive, order: &[Option<usize>], folder: &TempFolder) {
        let mut each = |page, bytes: Result<Vec<u8>>| {
            let stored = bytes.and_then(|b| Ok(folder.write(page, &b)?)).map_err(failure);
            self.state.lock().unwrap().pages[page] = Some(stored);
            self.changed.notify_all();
        };
        let result = guarded(|| archive.unpack(order, &self.closed, &mut each));
        let ended = Error::Broken("the archive ends before this page".into());
        let why = failure(result.err().unwrap_or(ended));
        for p in self.state.lock().unwrap().pages.iter_mut().filter(|p| p.is_none()) {
            *p = Some(Err(why.clone()));
        }
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn disk_failure() -> io::Error {
        io::Error::from_raw_os_error(5)
    }

    #[test]
    fn a_failing_disk_is_not_the_fault_of_the_archive() {
        let rar = rars::Error::from(disk_failure());
        let sevenz = sevenz_rust2::Error::Io(disk_failure(), "".into());
        for e in [Error::from(rar), sevenz.into()] {
            assert!(e.is_temporary(), "{e:?}");
        }
    }

    struct Failing;

    impl Archive for Failing {
        fn read<T>(
            &self,
            _: usize,
            _: &Cancel,
            _: impl FnOnce(&mut dyn Read, u64) -> Result<T>,
        ) -> Result<T> {
            unreachable!("a solid archive is unpacked in order")
        }

        fn unpack(
            &self,
            _: &[Option<usize>],
            _: &Cancel,
            each: &mut dyn FnMut(usize, Result<Vec<u8>>),
        ) -> Result<()> {
            each(0, Err(disk_failure().into()));
            Err(disk_failure().into())
        }
    }

    #[test]
    fn a_disk_that_fails_while_unpacking_is_not_the_fault_of_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |n: u64| Entry { name: format!("{n}.png"), size: 1, before: n, encrypted: false };
        let options = OpenOptions { temp: dir.path().into() };
        let book = ArchiveBook::new(Failing, vec![entry(0), entry(1)], &options).unwrap();
        for page in 0..2 {
            let e = book.size(page, &Cancel::default()).unwrap_err();
            assert!(e.is_temporary(), "{e:?}");
        }
    }
}
