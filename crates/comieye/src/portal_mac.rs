//! Stands in for `portal.rs` on macOS, which has no single window for this. A script shows the programs that know the
//! format, and from there the window with all programs.

use std::{ffi::OsStr, path::Path, process::Output};

use anyhow::{Result, bail};
use tokio::process::Command;

use crate::api::Words;

/// Shows the windows and waits until they are closed. They close when nobody waits any more.
pub async fn open_with(path: &Path, words: &Words) -> Result<()> {
    let script = ["-l", "JavaScript", "-e", include_str!("portal_mac.js")].map(OsStr::new);
    let given = [path.as_os_str(), words.title.as_ref(), words.other.as_ref()];
    let chosen = run("/usr/bin/osascript", script.into_iter().chain(given)).await?;
    // Empty when the user has chosen nothing.
    let chosen = String::from_utf8(chosen.stdout)?;
    let program = chosen.trim_end_matches('\n');
    if !program.is_empty() {
        run("/usr/bin/open", ["-a".as_ref(), program.as_ref(), path.as_os_str()]).await?;
    }
    Ok(())
}

async fn run<'a>(program: &str, args: impl IntoIterator<Item = &'a OsStr>) -> Result<Output> {
    let answer = Command::new(program).args(args).kill_on_drop(true).output().await?;
    if !answer.status.success() {
        eprintln!("{program}: {}", String::from_utf8_lossy(&answer.stderr).trim_end());
        bail!("The desktop could not open the book.");
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Running it would open a window.
    #[tokio::test]
    async fn macos_understands_the_script() {
        let dir = tempfile::tempdir().unwrap();
        let args = ["-l", "JavaScript", "-o"].map(OsStr::new);
        let (out, script) = (dir.path().join("a.scpt"), dir.path().join("a.js"));
        std::fs::write(&script, include_str!("portal_mac.js")).unwrap();
        run("/usr/bin/osacompile", args.into_iter().chain([out.as_os_str(), script.as_os_str()]))
            .await
            .unwrap();
    }
}
