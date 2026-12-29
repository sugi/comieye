//! The Recycle Bin of Windows.

use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

use windows::{
    Win32::{
        Foundation::E_ABORT,
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOF_NO_UI, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
            IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
            SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement},
};

use super::{all_or_none, rename};
use crate::os::without_prefix;

/// Moves all files or none. Returns their places in the Recycle Bin.
pub fn take_all(files: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let undo = |from: &Path, place: &PathBuf| {
        rename(place, from)?;
        // What Windows knows about `$Rxyz` is in `$Ixyz`.
        let name = place.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("$R"));
        name.map_or(Ok(()), |n| fs::remove_file(place.with_file_name(format!("$I{n}"))))
    };
    // The shell needs a thread that nothing else has set up in another way.
    let run = || {
        // SAFETY: the second call belongs to the first, and everything between them is gone by then.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        let taken = all_or_none(files, take, undo);
        unsafe { CoUninitialize() };
        taken
    };
    thread::scope(|s| s.spawn(run).join()).unwrap_or_else(|_| Err(io::Error::other("the shell failed")))
}

/// Returns the place in the Recycle Bin.
fn take(book: &Path) -> io::Result<PathBuf> {
    let place = Arc::new(Mutex::new(None));
    let sink: IFileOperationProgressSink = Sink { place: place.clone() }.into();
    let path = HSTRING::from(without_prefix(book).as_path());
    // SAFETY: this thread has started COM.
    let aborted = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&path, None)?;
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation
            .SetOperationFlags(FOF_NO_UI | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE | FOFX_RECYCLEONDELETE)?;
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations().and_then(|()| Ok(operation.GetAnyOperationsAborted()?.as_bool()))
    };
    let place = place.lock().unwrap().take();
    match (place, aborted) {
        (Some(place), _) => Ok(place),
        (None, Err(e)) if e.code() != E_ABORT => Err(e.into()),
        _ if book.symlink_metadata().is_ok() => {
            Err(io::Error::other("Windows has no Recycle Bin for it, or the Recycle Bin is too small."))
        }
        _ => Err(io::Error::other("it is not known where the book went")),
    }
}

#[implement(IFileOperationProgressSink)]
struct Sink {
    place: Arc<Mutex<Option<PathBuf>>>,
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    /// Without this, Windows deletes for good what it cannot put into the Recycle Bin.
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { Err(E_ABORT.into()) } else { Ok(()) }
    }

    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, done: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        done.ok()?;
        if let Some(new) = new.as_ref() {
            // SAFETY: the text belongs to this function, which frees it.
            unsafe {
                let name = new.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = name.to_hstring().to_os_string();
                CoTaskMemFree(Some(name.0.cast()));
                *self.place.lock().unwrap() = Some(path.into());
            }
        }
        Ok(())
    }

    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// For trials: moves all files or none to a plain folder.
pub fn take_all_to(home: &Path, files: &[PathBuf]) -> io::Result<()> {
    let folder = home.join("files");
    fs::create_dir_all(&folder)?;
    let take = |book: &Path| {
        let place = folder.join(book.file_name().ok_or(ErrorKind::InvalidFilename)?);
        rename(book, &place).map(|()| place)
    };
    all_or_none(files, take, |from, place| rename(place, from)).map(drop)
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::{symlink_dir, symlink_file};

    use super::*;

    /// Links go alone. When a later file cannot follow, the first ones return, so nothing stays in the real bin.
    #[test]
    fn the_bin_gets_all_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().canonicalize().unwrap().join(name);
        fs::write(path("本 1.zip"), "book").unwrap();
        fs::create_dir(path("pages")).unwrap();
        fs::write(path("pages/1.jpg"), "page").unwrap();
        symlink_file(path("本 1.zip"), path("link.zip")).unwrap();
        symlink_dir(path("pages"), path("linked")).unwrap();
        let files = ["link.zip", "linked", "本 1.zip", "pages", "missing.zip"].map(path);
        take_all(&files).unwrap_err();
        assert_eq!(fs::read(path("本 1.zip")).unwrap(), b"book");
        assert_eq!(fs::read(path("pages/1.jpg")).unwrap(), b"page");
        assert!(path("link.zip").is_symlink() && path("linked").is_symlink());
    }

    /// Uses the real bin, so the test takes back what it put in.
    #[test]
    fn the_bin_keeps_the_books_that_it_gets() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().canonicalize().unwrap().join(name);
        fs::write(path("book.zip"), "book").unwrap();
        fs::create_dir(path("pages")).unwrap();
        fs::write(path("pages/1.jpg"), "page").unwrap();
        symlink_dir(path("pages"), path("linked")).unwrap();
        let files = ["linked", "book.zip", "pages"].map(path);
        let places = take_all(&files).unwrap();
        assert!(files.iter().all(|f| f.symlink_metadata().is_err()));
        for (from, place) in files.iter().zip(&places) {
            assert!(place.components().any(|c| c.as_os_str() == "$Recycle.Bin"), "{}", place.display());
            rename(place, from).unwrap();
            let name = place.file_name().unwrap().to_str().unwrap().replacen("$R", "$I", 1);
            fs::remove_file(place.with_file_name(name)).unwrap();
        }
        assert!(files[0].is_symlink());
        assert_eq!(fs::read(&files[1]).unwrap(), b"book");
        assert_eq!(fs::read(files[2].join("1.jpg")).unwrap(), b"page");
    }

    /// Windows would delete such a book for good. Only in GitHub Actions, because it changes the settings of the bin.
    #[test]
    fn a_book_that_the_bin_does_not_take_stays() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return eprintln!("not checked: this is not GitHub Actions");
        }
        let run = |program: &str, args: &[&str]| {
            let out = std::process::Command::new(program).args(args).output().unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().canonicalize().unwrap().join("book.zip");
        let drive = &without_prefix(&book).to_str().unwrap()[..3].to_owned();
        let volume = run("mountvol", &[drive, "/L"]);
        let volume = &volume[volume.find('{').unwrap()..=volume.find('}').unwrap()];
        let key =
            format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume}");
        for (capacity, nuke) in [("50000", "1"), ("1", "0")] {
            for (name, value) in [("MaxCapacity", capacity), ("NukeOnDelete", nuke)] {
                run("reg", &["add", &key, "/v", name, "/t", "REG_DWORD", "/d", value, "/f"]);
            }
            fs::write(&book, vec![1; 5 << 20]).unwrap();
            let taken = take_all(std::slice::from_ref(&book));
            let there = [book.exists(), taken.as_ref().is_ok_and(|p| p[0].exists())];
            eprintln!("capacity {capacity}, nuke {nuke}: {taken:?} {there:?}");
            assert_eq!(there.iter().filter(|t| **t).count(), 1, "{taken:?}");
        }
        run("reg", &["delete", &key, "/f"]);
    }

    #[test]
    fn a_folder_for_trials_replaces_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (home, book) = (dir.path().join("Trash"), dir.path().join("book.zip"));
        fs::write(&book, "one").unwrap();
        take_all_to(&home, std::slice::from_ref(&book)).unwrap();
        fs::write(&book, "two").unwrap();
        let e = take_all_to(&home, std::slice::from_ref(&book)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(home.join("files/book.zip")).unwrap(), b"one");
        assert_eq!(fs::read(&book).unwrap(), b"two");
    }
}
