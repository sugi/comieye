use std::{
    fs,
    io::{self, Cursor},
    path::Path,
};

use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, EncoderConfiguration, Password, SourceReader,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};

use crate::{Entry, random, wide_pages};

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// All files in one block, so that a page needs all pages before it.
    pub solid: bool,
    /// The output differs each time.
    pub encrypted: bool,
    pub encrypted_names: bool,
}

pub const SOLID: Options = Options { solid: true, encrypted: false, encrypted_names: false };

pub fn write_set(dir: &Path, pages: &[Entry]) -> io::Result<()> {
    fs::write(dir.join("plain.7z"), sevenz(pages, Options::default()))?;
    fs::write(dir.join("solid.7z"), sevenz(pages, SOLID))
}

/// The pages of `wide-page.zip` in a solid book, with a file of 24 MB after the third page.
pub fn slow() -> Vec<u8> {
    let mut entries = wide_pages();
    let mut rnd = random(0);
    // Six bits of each byte are used, so that it has to be decoded byte by byte.
    let filler = (0..24 << 20).map(|_| rnd() as u8 & 0x3f).collect();
    entries.insert(3, ("filler.bin".into(), filler));
    sevenz(&entries, SOLID)
}

pub fn sevenz(entries: &[Entry], options: Options) -> Vec<u8> {
    let mut w = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    let mut methods = vec![EncoderConfiguration::from(Lzma2Options::from_level_mt(1, 8, 1 << 20))];
    if options.encrypted {
        methods.insert(0, AesEncoderOptions::new(Password::from("secret")).into());
    }
    w.set_content_methods(methods);
    w.set_encrypt_header(options.encrypted_names);
    let files = entries.iter().map(|(name, bytes)| (ArchiveEntry::new_file(name), &bytes[..]));
    if options.solid {
        let (files, data) = files.map(|(f, d)| (f, SourceReader::from(d))).unzip();
        w.push_archive_entries(files, data).unwrap();
    } else {
        for (file, data) in files {
            w.push_archive_entry(file, Some(data)).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}
