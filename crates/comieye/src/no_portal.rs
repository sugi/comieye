//! Stands in for `portal.rs` where the desktop has no `xdg-desktop-portal`.

use std::path::Path;

use anyhow::{Result, bail};

pub const AVAILABLE: bool = false;

pub async fn open_with(_: &Path) -> Result<()> {
    bail!("comieye cannot show a window for choosing a program on this system.")
}
