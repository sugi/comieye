//! PDFium draws in a process of its own. A file can make it use any amount of memory and time, and no check of the
//! file beforehand can rule that out.

use std::{
    io::Write,
    mem::ManuallyDrop,
    process::{Command, Stdio, exit},
};

use rustix::process::{Resource, Rlimit, Signal, getpid, kill_process, setrlimit};

use super::*;

/// Besides the pixels of the page.
const MEMORY: u64 = 1 << 30;
/// Each may use that much memory.
const AT_ONCE: usize = 4;
const LONGEST: Duration = Duration::from_secs(20);
/// Exit code when PDFium cannot be loaded.
const NO_PDFIUM: i32 = 2;

/// The last one is for test programs, which Cargo puts into `build/PACKAGE/HASH/out`.
const FOLDERS: &[&str] = if cfg!(debug_assertions) { &[".", "..", "../../../.."] } else { &[".", ".."] };

fn program() -> Result<PathBuf> {
    let name = "comieye-pdf";
    beside_program(FOLDERS, name).ok_or_else(|| {
        Error::Incomplete(format!("PDF books need the program {name}, which is not installed"))
    })
}

/// Waits until fewer than [`AT_ONCE`] are drawing.
fn wait_for_a_place() -> impl Drop {
    static DRAWING: Mutex<usize> = Mutex::new(0);
    static CHANGED: Condvar = Condvar::new();
    struct Taken;
    impl Drop for Taken {
        fn drop(&mut self) {
            *DRAWING.lock().unwrap() -= 1;
            CHANGED.notify_one();
        }
    }
    *CHANGED.wait_while(DRAWING.lock().unwrap(), |n| *n == AT_ONCE).unwrap() += 1;
    Taken
}

/// The page as BGRx.
pub(super) fn draw(file: &File, page: usize, (w, h): (u32, u32), cancel: &Cancel) -> Result<Vec<u8>> {
    let _place = wait_for_a_place();
    cancel.check()?;
    let mut child = Command::new(program()?)
        .args([page.to_string(), w.to_string(), h.to_string()])
        .stdin(file.try_clone()?)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let size = w as usize * h as usize * 4;
    let mut bgrx = Vec::with_capacity(size);
    let read = child.stdout.take().expect("piped").read_to_end(&mut bgrx);
    let status = child.wait()?;
    read?;
    match status.code() {
        Some(0) if bgrx.len() == size => Ok(bgrx),
        Some(NO_PDFIUM) => Err(Error::Incomplete("PDF books need comieye-pdf: it cannot load PDFium".into())),
        // PDFium ends the program when it gets no more memory.
        None => Err(Error::TooLarge("page")),
        _ => Err(Error::Broken("damaged PDF page".into())),
    }
}

/// The other side: draws the page of the file on standard input.
pub fn main() -> Result<()> {
    let numbers: Vec<u32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let [page, w, h] = numbers[..] else { return Err(Error::NoSuchPage) };
    let mut bgrx = vec![0; w as usize * h as usize * 4];
    let limit = |what, most| setrlimit(what, Rlimit { current: Some(most), maximum: Some(most) });
    limit(Resource::Data, MEMORY + bgrx.len() as u64).map_err(io::Error::from)?;
    limit(Resource::Core, 0).map_err(io::Error::from)?;
    std::thread::spawn(|| {
        std::thread::sleep(LONGEST);
        kill_process(getpid(), Signal::KILL)
    });
    // Opened again, because the position in the file belongs to all who share it.
    let file = File::open("/proc/self/fd/0")?;
    let (pdfium, _lock) = pdfium().unwrap_or_else(|e| {
        eprintln!("{e}");
        exit(NO_PDFIUM)
    });
    // Nothing is closed. When PDFium gets no more memory it leaves with an exception, and closing would then wait
    // for ever for a lock.
    let document = ManuallyDrop::new(load(pdfium, &file)?);
    let page = ManuallyDrop::new(document.pages().get(page as PdfPageIndex).map_err(error)?);
    let (w, h) = (w as i32, h as i32);
    let bitmap = PdfBitmap::from_bytes(w, h, PdfBitmapFormat::BGRx, &mut bgrx).map_err(error)?;
    let mut bitmap = ManuallyDrop::new(bitmap);
    let config = PdfRenderConfig::new().set_fixed_size(w, h).set_reverse_byte_order(false);
    page.render_into_bitmap_with_config(&mut bitmap, &config).map_err(error)?;
    io::stdout().write_all(&bgrx)?;
    Ok(())
}
