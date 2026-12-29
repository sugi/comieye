use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read},
    os::windows::{fs::FileExt, io::AsHandle},
    path::{Component, Path, PathBuf, Prefix, absolute},
    process::ExitStatus,
};

use windows::Win32::System::{
    Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode},
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    },
    Threading::{GetCurrentProcess, TerminateProcess},
};

/// Reads from this place, whatever other readers of the file do. Can give less than was asked for.
pub fn read_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    file.seek_read(buf, at)
}

pub fn read_exact_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    struct From<'a>(&'a File, u64);
    impl Read for From<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = read_at(self.0, buf, self.1)?;
            self.1 += n as u64;
            Ok(n)
        }
    }
    From(file, at).read_exact(buf)
}

/// The same for all paths that lead to one file or folder.
///
/// This is a path, because some network drives give every file the same number.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId(PathBuf);

pub fn file_id(path: &Path) -> io::Result<FileId> {
    path.canonicalize().map(FileId)
}

/// The path as a scan of the library would find it. The one of the system starts with `\\?\`, and with the name of the
/// server for a network drive.
pub fn full_path(path: &Path) -> io::Result<PathBuf> {
    let (given, real) = (absolute(path)?, without_prefix(&path.canonicalize()?));
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
    Ok(if drive(&given) == drive(&real) { real } else { given })
}

/// Takes the `\\?\` away, which many programs and the shell do not understand.
pub fn without_prefix(path: &Path) -> PathBuf {
    let mut parts = path.components();
    let start = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::VerbatimDisk(letter) => format!("{}:\\", letter as char).into(),
            Prefix::VerbatimUNC(server, share) => {
                let mut start = std::ffi::OsString::from(r"\\");
                start.push(server);
                start.push(r"\");
                start.push(share);
                start.push(r"\");
                PathBuf::from(start)
            }
            _ => return path.into(),
        },
        _ => return path.into(),
    };
    start.join(parts.as_path().strip_prefix(r"\").unwrap_or(parts.as_path()))
}

/// Makes a file if needed. The folder decides who can read it, and the usual one belongs to the user alone.
pub fn create_private_file(path: &Path) -> io::Result<()> {
    OpenOptions::new().append(true).create(true).open(path).map(drop)
}

/// Folders cannot be locked here, so this file in them is.
const LOCK: &str = "lock";

/// Makes a folder and locks it. `None` when the name is taken.
pub fn create_locked_folder(path: &Path) -> io::Result<Option<File>> {
    match fs::create_dir(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(None),
        r => r?,
    }
    // Until the lock is held, another process may take the folder for a leftover and remove it.
    let lock = match File::create(path.join(LOCK)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        r => r?,
    };
    lock.lock()?;
    Ok(path.join(LOCK).exists().then_some(lock))
}

/// Removes a folder of [`create_locked_folder`] unless a running process holds its lock.
pub fn remove_unlocked_folder(path: &Path) -> io::Result<()> {
    let lock = File::create(path.join(LOCK))?;
    if lock.try_lock().is_ok() { fs::remove_dir_all(path) } else { Ok(()) }
}

/// The file that this process got as standard input.
pub fn standard_input() -> io::Result<File> {
    Ok(File::from(io::stdin().as_handle().try_clone_to_owned()?))
}

/// Ends this process when it uses more than this many bytes. Nothing of its memory is written to disk then, and no
/// window reports it.
pub fn limit_memory(most: u64) -> io::Result<()> {
    let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limit.ProcessMemoryLimit = most as usize;
    // SAFETY: the pointer and the size are those of `limit`. The job stays open until this process ends.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        let job = CreateJobObjectW(None, None)?;
        let size = size_of_val(&limit) as u32;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limit).cast(), size)?;
        AssignProcessToJobObject(job, GetCurrentProcess())?;
    }
    Ok(())
}

/// Exit codes from here on are errors of the system, such as a wrong access to memory. PDFium and Rust also end with
/// one when they get no more memory.
const FIRST_CRASH: u32 = 0x8000_0000;

/// Ends this process without running any more of its code.
pub fn end_at_once() {
    // SAFETY: the handle of the own process is always valid.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), FIRST_CRASH) };
}

/// Whether the process did not end by itself.
pub fn was_ended(status: ExitStatus) -> bool {
    status.code().is_some_and(|c| c as u32 >= FIRST_CRASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_look_as_people_write_them() {
        for (path, plain) in [
            (r"\\?\C:\books\本 1.zip", r"C:\books\本 1.zip"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\server\share\a.zip", r"\\server\share\a.zip"),
            (r"\\server\share\a.zip", r"\\server\share\a.zip"),
            (r"C:\books", r"C:\books"),
        ] {
            assert_eq!(without_prefix(Path::new(path)).to_str(), Some(plain));
        }
    }

    #[test]
    fn a_path_in_other_letters_is_the_one_that_a_scan_finds() {
        let dir = tempfile::tempdir().unwrap();
        let folder = without_prefix(&dir.path().canonicalize().unwrap());
        fs::write(folder.join("Book.zip"), "").unwrap();
        let given = folder.join("x").join("..").join("bOOK.ZIP");
        assert_eq!(full_path(&given).unwrap().to_str(), folder.join("Book.zip").to_str());
        assert!(full_path(&folder.join("none.zip")).is_err());
    }
}
