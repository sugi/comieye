//! Stands in for `portal.rs` on Windows, which has a window for this of its own.

use std::path::Path;

use anyhow::{Result, bail};
use windows::{
    Win32::{
        Foundation::ERROR_CANCELLED,
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        UI::Shell::{OAIF_EXEC, OAIF_HIDE_REGISTRATION, OPENASINFO, SHOpenWithDialog},
    },
    core::{HSTRING, PCWSTR},
};

use crate::api::Words;

/// Shows the window and waits until it is closed.
pub async fn open_with(path: &Path, _: &Words) -> Result<()> {
    let path = HSTRING::from(path);
    let (told, answer) = tokio::sync::oneshot::channel();
    // The shell needs a thread that nothing else has set up in another way.
    std::thread::spawn(move || drop(told.send(ask(&path))));
    match answer.await? {
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => {
            eprintln!("SHOpenWithDialog: {e}");
            bail!("The desktop could not open the book.")
        }
        _ => Ok(()),
    }
}

fn ask(path: &HSTRING) -> windows::core::Result<()> {
    let info = OPENASINFO {
        pcszFile: PCWSTR(path.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    // SAFETY: `info` and its text live until the window is closed. The last call belongs to the first.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let answer = SHOpenWithDialog(None, &info);
        CoUninitialize();
        answer
    }
}
