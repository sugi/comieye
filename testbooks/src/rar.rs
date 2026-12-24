//! RAR 5.0 archives with stored files, written from the public description of the format.

use std::{fs, io, path::Path};

use crate::Entry;

const SIGNATURE: &[u8] = b"Rar!\x1a\x07\x01\x00";
const HAS_EXTRA: u64 = 1;
const HAS_DATA: u64 = 2;

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub solid: bool,
    /// Only marks the files as encrypted.
    pub encrypted: bool,
    /// A file, and the unpacked size that it claims.
    pub claim: Option<(usize, u64)>,
}

pub const SOLID: Options = Options { solid: true, encrypted: false, claim: None };

pub fn write_set(dir: &Path, pages: &[Entry]) -> io::Result<()> {
    fs::write(dir.join("plain.rar"), rar(pages, Options::default()))?;
    fs::write(dir.join("solid.rar"), rar(pages, SOLID))?;
    // Compressed, five pages and ComicInfo.xml. Made with the `rars` program from pages of this crate.
    fs::write(dir.join("packed-solid-rar4.rar"), include_bytes!("../files/packed-solid-rar4.rar"))?;
    fs::write(dir.join("packed-solid-rar5.rar"), include_bytes!("../files/packed-solid-rar5.rar"))
}

/// Seven bits at a time, lowest first. The top bit says that more follow.
fn number(out: &mut Vec<u8>, mut v: u64) {
    while v > 0x7f {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn numbers(v: &[u64]) -> Vec<u8> {
    let mut out = Vec::new();
    v.iter().for_each(|&n| number(&mut out, n));
    out
}

fn block(out: &mut Vec<u8>, kind: u64, fields: &[u8], extra: &[u8], data: Option<&[u8]>) {
    let mut flags = 0;
    let mut sizes = Vec::new();
    if !extra.is_empty() {
        flags |= HAS_EXTRA;
        number(&mut sizes, extra.len() as u64);
    }
    if let Some(d) = data {
        flags |= HAS_DATA;
        number(&mut sizes, d.len() as u64);
    }
    let body = [&numbers(&[kind, flags]), &sizes, fields, extra].concat();
    let mut header = numbers(&[body.len() as u64]);
    header.extend(body);
    out.extend(crc32fast::hash(&header).to_le_bytes());
    out.extend(header);
    out.extend(data.unwrap_or_default());
}

pub fn rar(entries: &[Entry], options: Options) -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    block(&mut out, 1, &numbers(&[if options.solid { 4 } else { 0 }]), &[], None);
    for (i, (name, bytes)) in entries.iter().enumerate() {
        const HAS_CRC: u64 = 4;
        const CONTINUES: u64 = 0x40;
        const UNIX: u64 = 1;
        let size = options.claim.filter(|c| c.0 == i).map_or(bytes.len() as u64, |c| c.1);
        let mut fields = numbers(&[HAS_CRC, size, 0o100644]);
        fields.extend(crc32fast::hash(bytes).to_le_bytes());
        fields.extend(numbers(&[
            if options.solid && i > 0 { CONTINUES } else { 0 },
            UNIX,
            name.len() as u64,
        ]));
        fields.extend(name.as_bytes());
        // Kind, version, flags, rounds, then salt and start value.
        let mut extra = Vec::new();
        if options.encrypted {
            let record = [vec![1, 0, 0, 15], vec![0; 32]].concat();
            number(&mut extra, record.len() as u64);
            extra.extend(record);
        }
        block(&mut out, 2, &fields, &extra, Some(bytes));
    }
    block(&mut out, 5, &numbers(&[0]), &[], None);
    out
}

/// An archive whose list of files is encrypted too.
pub fn rar_with_encrypted_names() -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    let fields = [vec![0, 0, 15], vec![0; 16]].concat();
    block(&mut out, 4, &fields, &[], None);
    out.extend([0; 64]);
    out
}

/// Every file claims to go on from a volume before this one, but there is only one volume.
pub fn continued_files(count: usize) -> Vec<u8> {
    let header = |body: &[u8]| {
        let sized = [&numbers(&[body.len() as u64]), body].concat();
        [&crc32fast::hash(&sized).to_le_bytes()[..], &sized].concat()
    };
    let name = b"1.png";
    let file = [&numbers(&[2, 8, 0, 0, 0o100644, 0, 1, name.len() as u64]), &name[..]].concat();
    let (main, end) = (header(&numbers(&[1, 0, 0])), header(&numbers(&[5, 0, 0])));
    [SIGNATURE, &main, &header(&file).repeat(count), &end].concat()
}
