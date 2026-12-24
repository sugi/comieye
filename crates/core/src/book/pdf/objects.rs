//! Reads single objects of a PDF file.
//!
//! PDFium does not tell whether an image has a mask, a `Decode` array or a colour profile, it works for one
//! thread at a time, and it keeps what it has read in memory. This reader has none of these limits. It gives
//! up with `None` on anything damaged or unusual, and then PDFium draws the page.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Read,
    os::unix::fs::FileExt,
    sync::{Arc, Mutex},
};

use super::MAX_PAGE_BYTES;

/// Longest text of one object or cross-reference table.
const MAX_TEXT: usize = 16 << 20;
/// Longest unpacked stream of objects.
const MAX_PACK: u64 = 16 << 20;
const MAX_OBJECTS: usize = 1 << 20;
const MAX_DEPTH: usize = 32;
const PACKS_KEPT: usize = 4;

pub type Dict = BTreeMap<String, Object>;

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Null,
    Bool(bool),
    Number(f64),
    Name(String),
    /// The content is never needed.
    Text,
    Array(Vec<Object>),
    Dict(Dict),
    Ref(u32),
    /// An operator of a page, or a word of the file structure such as `obj`.
    Word(String),
}

impl Object {
    pub fn number(&self) -> Option<f64> {
        if let Self::Number(n) = self { Some(*n) } else { None }
    }

    pub fn name(&self) -> Option<&str> {
        if let Self::Name(n) = self { Some(n) } else { None }
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self, Self::Word(w) if w == word)
    }

    fn has_ref(&self) -> bool {
        match self {
            Self::Ref(_) => true,
            Self::Array(a) => a.iter().any(Self::has_ref),
            Self::Dict(d) => d.values().any(Self::has_ref),
            _ => false,
        }
    }
}

pub struct Lexer<'a> {
    data: &'a [u8],
    at: usize,
    depth: usize,
}

const SPACE: &[u8] = b"\0\t\n\x0c\r ";
const DELIMITERS: &[u8] = b"()<>[]{}/%";

impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0, depth: 0 }
    }

    fn rest(&self) -> &'a [u8] {
        &self.data[self.at..]
    }

    fn skip_space(&mut self) {
        while let Some(&b) = self.rest().first() {
            if b == b'%' {
                self.skip_until(|b| b == b'\n' || b == b'\r');
            } else if SPACE.contains(&b) {
                self.at += 1;
            } else {
                return;
            }
        }
    }

    fn skip_until(&mut self, end: impl Fn(u8) -> bool) -> &'a [u8] {
        let rest = self.rest();
        let n = rest.iter().position(|&b| end(b)).unwrap_or(rest.len());
        self.at += n;
        &rest[..n]
    }

    /// Gets past something that `next` cannot read.
    pub fn skip_byte(&mut self) {
        self.at = (self.at + 1).min(self.data.len());
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_space();
        self.rest().is_empty()
    }

    /// `None` at the end of the data and on a mistake in it.
    pub fn next(&mut self) -> Option<Object> {
        self.skip_space();
        match *self.rest() {
            [b'/', ..] => Some(self.name()),
            [b'(', ..] => self.text(),
            [b'<', b'<', ..] => {
                self.at += 2;
                let items = self.list(b">>")?;
                let mut dict = Dict::new();
                let mut items = items.into_iter();
                while let Some(key) = items.next() {
                    let Object::Name(key) = key else { return None };
                    dict.insert(key, items.next()?);
                }
                Some(Object::Dict(dict))
            }
            [b'<', ..] => {
                self.skip_until(|b| b == b'>');
                self.rest().first()?;
                self.at += 1;
                Some(Object::Text)
            }
            [b'[', ..] => {
                self.at += 1;
                self.list(b"]").map(Object::Array)
            }
            [b, ..] if DELIMITERS.contains(&b) => None,
            [] => None,
            _ => self.word(),
        }
    }

    fn number(&mut self) -> Option<f64> {
        self.next()?.number()
    }

    fn regular(&mut self) -> &'a [u8] {
        self.skip_until(|b| SPACE.contains(&b) || DELIMITERS.contains(&b))
    }

    fn name(&mut self) -> Object {
        self.at += 1;
        let mut raw = self.regular();
        let mut name = Vec::with_capacity(raw.len());
        while let [b, rest @ ..] = raw {
            let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
            match (b, rest) {
                (b'#', [h, l, after @ ..]) if hex(*h).is_some() && hex(*l).is_some() => {
                    name.push(hex(*h).unwrap_or(0) << 4 | hex(*l).unwrap_or(0));
                    raw = after;
                }
                _ => {
                    name.push(*b);
                    raw = rest;
                }
            }
        }
        Object::Name(String::from_utf8_lossy(&name).into_owned())
    }

    fn text(&mut self) -> Option<Object> {
        let mut open = 0;
        while let Some(&b) = self.rest().first() {
            self.at = (self.at + if b == b'\\' { 2 } else { 1 }).min(self.data.len());
            open += (b == b'(') as usize;
            if b == b')' {
                open -= 1;
                if open == 0 {
                    return Some(Object::Text);
                }
            }
        }
        None
    }

    fn word(&mut self) -> Option<Object> {
        let start = self.at;
        let word = self.regular();
        if matches!(word, [b'0'..=b'9' | b'+' | b'-' | b'.', ..]) {
            let digits = word.iter().all(|b| b"0123456789+-.".contains(b));
            let number = std::str::from_utf8(word).ok().filter(|_| digits).and_then(|w| w.parse().ok());
            if number.is_none() && self.at < self.data.len() {
                self.at = start;
            }
            return number.map(Object::Number);
        }
        Some(match word {
            b"null" => Object::Null,
            b"true" => Object::Bool(true),
            b"false" => Object::Bool(false),
            w => Object::Word(String::from_utf8_lossy(w).into_owned()),
        })
    }

    fn list(&mut self, close: &[u8]) -> Option<Vec<Object>> {
        if self.depth == MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let mut items = Vec::new();
        loop {
            self.skip_space();
            if self.rest().starts_with(close) {
                self.at += close.len();
                self.depth -= 1;
                return Some(items);
            }
            match self.next()? {
                Object::Word(w) if w == "R" => {
                    let [.., Object::Number(id), Object::Number(_)] = items[..] else { return None };
                    items.truncate(items.len() - 2);
                    items.push(Object::Ref(id as u32));
                }
                Object::Word(_) => return None,
                o => items.push(o),
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Place {
    Free,
    At(u64),
    /// In the stream of objects with this number.
    Packed(u32),
}

pub struct Stream {
    pub dict: Dict,
    start: u64,
}

pub struct Data {
    pub bytes: Vec<u8>,
    /// The filter that is still to be undone, and its parameters.
    pub filter: Option<(String, Dict)>,
}

struct Pack {
    bytes: Vec<u8>,
    places: HashMap<u32, usize>,
}

pub struct Objects {
    file: File,
    len: u64,
    places: HashMap<u32, Place>,
    trailer: Dict,
    packs: Mutex<Vec<(u32, Arc<Pack>)>>,
}

impl Objects {
    pub fn open(file: File) -> Option<Self> {
        let len = file.metadata().ok()?.len();
        let mut objects =
            Self { file, len, places: HashMap::new(), trailer: Dict::new(), packs: Mutex::default() };
        if objects.read(0, 5)? != b"%PDF-" {
            return None;
        }
        let end = objects.read(len.saturating_sub(2048), 2048)?;
        let word = b"startxref";
        let at = end.windows(word.len()).rposition(|w| w == word)?;
        let start = Lexer::new(&end[at + word.len()..]).number()?;
        objects.read_places(start as u64)?;
        // The data of an encrypted file is of no use here.
        if objects.trailer.contains_key("Encrypt") { None } else { Some(objects) }
    }

    fn read(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        let len = (len as u64).min(self.len.checked_sub(at)?);
        let mut data = vec![0; len as usize];
        self.file.read_exact_at(&mut data, at).ok()?;
        Some(data)
    }

    /// Reads only as much of the file as `parse` needs.
    fn parse<T>(&self, at: u64, parse: impl Fn(&mut Lexer) -> Option<T>) -> Option<T> {
        let mut size = 4 << 10;
        loop {
            let data = self.read(at, size)?;
            let mut l = Lexer::new(&data);
            let found = parse(&mut l);
            let cut_off = l.at >= data.len() && data.len() == size;
            if !cut_off || size >= MAX_TEXT {
                return found.filter(|_| !cut_off);
            }
            size *= 16;
        }
    }

    /// Follows the cross-reference tables and streams from the newest to the oldest.
    fn read_places(&mut self, start: u64) -> Option<()> {
        let mut todo = vec![start];
        let mut seen = HashSet::new();
        while let Some(at) = todo.pop() {
            if !seen.insert(at) {
                return None;
            }
            let table = self.parse(at, |l| if l.next()?.is_word("xref") { table(l) } else { Some(None) })?;
            let (places, trailer) = match table {
                Some(t) => t,
                None => self.places_in_stream(at)?,
            };
            for (id, place) in places {
                self.places.entry(id).or_insert(place);
            }
            if self.places.len() > MAX_OBJECTS {
                return None;
            }
            let older = |key: &str| trailer.get(key).and_then(Object::number).map(|n| n as u64);
            todo.extend(older("Prev"));
            todo.extend(older("XRefStm"));
            if self.trailer.is_empty() {
                self.trailer = trailer;
            }
        }
        Some(())
    }

    fn places_in_stream(&self, at: u64) -> Option<Table> {
        let (Object::Dict(dict), Some(start)) = self.object_at(at, None)? else { return None };
        let stream = Stream { dict, start };
        let data = self.unpack(&stream, MAX_PACK)?;
        if data.filter.is_some() {
            return None;
        }
        let dict = stream.dict;
        let numbers = |key: &str| -> Option<Vec<usize>> {
            let Object::Array(a) = dict.get(key)? else { return None };
            a.iter().map(|n| Some(n.number()? as usize)).collect()
        };
        let [a, b, c] = numbers("W")?[..] else { return None };
        if [a, b, c].iter().any(|&w| w > 8) || a + b + c == 0 {
            return None;
        }
        let index = match numbers("Index") {
            Some(i) => i,
            None => vec![0, dict.get("Size")?.number()? as usize],
        };
        let ids = index.chunks_exact(2).flat_map(|r| (r[0]..=usize::MAX).take(r[1])).take(MAX_OBJECTS);
        let value = |b: &[u8]| b.iter().fold(0u64, |v, &b| v << 8 | b as u64);
        let rows = data.bytes.chunks_exact(a + b + c).zip(ids).filter_map(|(row, id)| {
            let kind = if a == 0 { 1 } else { value(&row[..a]) };
            let place = match kind {
                0 => Place::Free,
                1 => Place::At(value(&row[a..a + b])),
                2 => Place::Packed(value(&row[a..a + b]).try_into().ok()?),
                _ => return None,
            };
            Some((id.try_into().ok()?, place))
        });
        Some((rows.collect(), dict))
    }

    /// The object, and where its data starts if it is a stream.
    fn object_at(&self, at: u64, id: Option<u32>) -> Option<(Object, Option<u64>)> {
        let (object, start) = self.parse(at, |l| {
            let number = l.number()?;
            l.number()?;
            if !l.next()?.is_word("obj") || id.is_some_and(|id| number != id as f64) {
                return None;
            }
            let object = l.next()?;
            let end = l.next()?;
            if end.is_word("endobj") {
                return Some((object, None));
            }
            let line = match l.rest() {
                _ if !end.is_word("stream") => return None,
                [b'\r', b'\n', ..] => 2,
                [b'\n', ..] => 1,
                rest => {
                    if rest.len() < 2 {
                        l.at = l.data.len();
                    }
                    return None;
                }
            };
            Some((object, Some(l.at + line)))
        })?;
        Some((object, start.map(|s| at + s as u64)))
    }

    fn get(&self, id: u32) -> Option<(Object, Option<u64>)> {
        match *self.places.get(&id)? {
            Place::Free => None,
            Place::At(at) => self.object_at(at, Some(id)),
            Place::Packed(pack) => {
                let pack = self.pack(pack)?;
                let object = Lexer::new(pack.bytes.get(*pack.places.get(&id)?..)?).next()?;
                Some((object, None))
            }
        }
    }

    fn pack(&self, id: u32) -> Option<Arc<Pack>> {
        if let Some((_, p)) = self.packs.lock().unwrap().iter().find(|p| p.0 == id) {
            return Some(p.clone());
        }
        // Everything needed for unpacking must be outside of packs, or a file could make this endless.
        let outside = |id: u32| match self.places.get(&id)? {
            Place::At(at) => self.object_at(*at, Some(id)),
            _ => None,
        };
        let (Object::Dict(all), Some(start)) = outside(id)? else { return None };
        let mut dict = Dict::new();
        for (key, mut value) in all {
            if let Object::Ref(id) = value {
                value = outside(id).map_or(Object::Null, |o| o.0);
            }
            if ["N", "First", "Length", "Filter", "DecodeParms"].contains(&key.as_str()) {
                if value.has_ref() {
                    return None;
                }
                dict.insert(key, value);
            }
        }
        let stream = Stream { dict, start };
        let data = self.unpack(&stream, MAX_PACK)?;
        if data.filter.is_some() {
            return None;
        }
        let first = stream.dict.get("First")?.number()? as usize;
        let mut l = Lexer::new(data.bytes.get(..first)?);
        let mut places = HashMap::new();
        while !l.at_end() {
            places.insert(l.number()? as u32, first.checked_add(l.number()? as usize)?);
        }
        let pack = Arc::new(Pack { bytes: data.bytes, places });
        let mut packs = self.packs.lock().unwrap();
        if packs.len() == PACKS_KEPT {
            packs.remove(0);
        }
        packs.push((id, pack.clone()));
        Some(pack)
    }

    pub fn resolve(&self, o: &Object) -> Option<Object> {
        let mut o = o.clone();
        for _ in 0..8 {
            let Object::Ref(id) = o else { return Some(o) };
            o = self.get(id)?.0;
        }
        None
    }

    /// `Null` when there is no such entry, `None` when it cannot be read.
    pub fn entry(&self, dict: &Dict, key: &str) -> Option<Object> {
        dict.get(key).map_or(Some(Object::Null), |o| self.resolve(o))
    }

    /// Empty when there is no such entry.
    pub fn dict(&self, dict: &Dict, key: &str) -> Option<Dict> {
        match self.entry(dict, key)? {
            Object::Dict(d) => Some(d),
            Object::Null => Some(Dict::new()),
            _ => None,
        }
    }

    pub fn numbers(&self, dict: &Dict, key: &str) -> Option<Vec<f64>> {
        let Object::Array(a) = self.entry(dict, key)? else { return None };
        a.iter().map(|o| self.resolve(o)?.number()).collect()
    }

    pub fn stream(&self, o: &Object) -> Option<Stream> {
        let Object::Ref(id) = o else { return None };
        let (Object::Dict(dict), Some(start)) = self.get(*id)? else { return None };
        Some(Stream { dict, start })
    }

    /// Undoes Flate compression, and at most one other filter remains.
    pub fn unpack(&self, s: &Stream, limit: u64) -> Option<Data> {
        self.unpack_start(s, limit).filter(|d| d.bytes.len() as u64 <= limit)
    }

    /// The same, but data that is longer than `limit` is cut off after one byte more.
    pub fn unpack_start(&self, s: &Stream, limit: u64) -> Option<Data> {
        let length = self.entry(&s.dict, "Length")?.number()? as u64;
        if length > MAX_PAGE_BYTES || s.dict.contains_key("F") {
            return None;
        }
        let end = b"endstream";
        let mut bytes = self.read(s.start, length as usize + end.len() + 2)?;
        // A wrong length would cut the data off.
        let after = Lexer::new(bytes.get(length as usize..)?).next()?;
        if !after.is_word("endstream") {
            return None;
        }
        bytes.truncate(length as usize);
        let list = |key: &str| -> Option<Vec<Object>> {
            match self.entry(&s.dict, key)? {
                Object::Array(a) => a.iter().map(|o| self.resolve(o)).collect(),
                Object::Null => Some(vec![]),
                o => Some(vec![o]),
            }
        };
        let mut parms = list("DecodeParms")?.into_iter();
        let mut filters = list("Filter")?.into_iter();
        while let Some(filter) = filters.next() {
            let parms = match parms.next() {
                Some(Object::Dict(d)) => d,
                None | Some(Object::Null) => Dict::new(),
                _ => return None,
            };
            let name = filter.name()?;
            if name != "FlateDecode" {
                let last = filters.next().is_none();
                return last.then(|| Data { bytes, filter: Some((name.to_string(), parms)) });
            }
            let mut out = Vec::new();
            let unpacked = flate2::read::ZlibDecoder::new(&bytes[..]);
            unpacked.take(limit + 1).read_to_end(&mut out).ok()?;
            if out.len() as u64 > limit {
                return Some(Data { bytes: out, filter: None });
            }
            bytes = self.undo_predictor(out, &parms)?;
        }
        Some(Data { bytes, filter: None })
    }

    fn undo_predictor(&self, data: Vec<u8>, parms: &Dict) -> Option<Vec<u8>> {
        let number = |key, default| match self.entry(parms, key)? {
            Object::Null => Some(default),
            o => o.number().map(|n| n as usize),
        };
        match number("Predictor", 1)? {
            1 => return Some(data),
            10..=15 => {}
            _ => return None,
        }
        let bits = number("Colors", 1)?.checked_mul(number("BitsPerComponent", 8)?)?;
        let row = bits.checked_mul(number("Columns", 1)?)?.div_ceil(8);
        let pixel = bits.div_ceil(8);
        if pixel == 0 || row == 0 || row >= data.len() {
            return if data.is_empty() { Some(data) } else { None };
        }
        let mut out: Vec<u8> = Vec::with_capacity(data.len());
        for line in data.chunks(row + 1) {
            let start = out.len();
            for (i, v) in line[1..].iter().enumerate() {
                let left = if i < pixel { 0 } else { out[start + i - pixel] };
                let above = if start == 0 { 0 } else { out[start + i - row] };
                let corner = if i < pixel || start == 0 { 0 } else { out[start + i - row - pixel] };
                let guess = match line[0] {
                    0 => 0,
                    1 => left,
                    2 => above,
                    3 => ((left as u16 + above as u16) / 2) as u8,
                    4 => paeth(left, above, corner),
                    _ => return None,
                };
                out.push(v.wrapping_add(guess));
            }
        }
        Some(out)
    }

    /// The pages in order, each with the entries it takes over from the nodes above it.
    pub fn pages(&self) -> Option<Vec<Page>> {
        const INHERITED: [&str; 4] = ["MediaBox", "CropBox", "Rotate", "Resources"];
        let root = self.dict(&self.trailer, "Root")?;
        let mut todo = vec![(root.get("Pages")?.clone(), Arc::new(Dict::new()), false)];
        let mut seen = HashSet::new();
        let mut pages = Vec::new();
        while let Some((node, above, is_page)) = todo.pop() {
            let Object::Ref(id) = node else { return None };
            if !seen.insert(id) {
                return None;
            }
            if is_page {
                pages.push(Page { id, above });
                continue;
            }
            let (Object::Dict(node), _) = self.get(id)? else { return None };
            let Object::Array(kids) = self.entry(&node, "Kids")? else {
                pages.push(Page { id, above });
                continue;
            };
            let mut own = (*above).clone();
            for key in INHERITED {
                own.extend(node.get(key).map(|v| (key.to_string(), v.clone())));
            }
            let own = Arc::new(own);
            // Then every kid is a page, and long lists need not be read one by one.
            let all_pages = self.entry(&node, "Count")?.number() == Some(kids.len() as f64);
            todo.extend(kids.into_iter().rev().map(|k| (k, own.clone(), all_pages)));
        }
        Some(pages)
    }

    pub fn page(&self, page: &Page) -> Option<Dict> {
        let (Object::Dict(own), _) = self.get(page.id)? else { return None };
        if own.contains_key("Kids") {
            return None;
        }
        let mut dict = (*page.above).clone();
        dict.extend(own);
        Some(dict)
    }
}

pub struct Page {
    id: u32,
    above: Arc<Dict>,
}

type Table = (Vec<(u32, Place)>, Dict);

/// The part after the word `xref`, up to the end of the trailer.
fn table(l: &mut Lexer) -> Option<Option<Table>> {
    let mut places = Vec::new();
    loop {
        match l.next()? {
            Object::Word(w) if w == "trailer" => {
                let Object::Dict(trailer) = l.next()? else { return None };
                return Some(Some((places, trailer)));
            }
            Object::Number(first) => {
                for id in (first as u32..=u32::MAX).take(l.number()? as usize) {
                    let (at, _, kind) = (l.number()?, l.number()?, l.next()?);
                    let used = kind.is_word("n");
                    if !used && !kind.is_word("f") {
                        return None;
                    }
                    places.push((id, if used { Place::At(at as u64) } else { Place::Free }));
                }
            }
            _ => return None,
        }
    }
}

fn paeth(left: u8, above: u8, corner: u8) -> u8 {
    let (a, b, c) = (left as i16, above as i16, corner as i16);
    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - c - c).abs());
    if pa <= pb && pa <= pc {
        left
    } else if pb <= pc {
        above
    } else {
        corner
    }
}
