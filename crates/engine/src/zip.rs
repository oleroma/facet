//! Reads zip files piece by piece, so that a big one never has to be in memory as a whole.

use crate::parse::Res;
use flate2::read::DeflateDecoder;
use std::io::Read;

/// Where a zip comes from: a file, memory or the web.
pub trait Source {
    /// The size of the whole file.
    fn size(&self) -> Res<u64>;
    /// Up to `length` bytes from `start`, fewer only at the end.
    fn read(&self, start: u64, length: u64) -> Res<Vec<u8>>;
}

impl Source for &[u8] {
    fn size(&self) -> Res<u64> {
        Ok(self.len() as u64)
    }
    fn read(&self, start: u64, length: u64) -> Res<Vec<u8>> {
        let from = start.min(self.len() as u64) as usize;
        Ok(self[from..from + (self.len() - from).min(length as usize)].to_vec())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// With forward slashes, from the top of the zip.
    pub path: String,
    pub size: u64,
    pub packed: u64,
    /// Where its own header starts.
    pub at: u64,
    pub method: u16,
    pub locked: bool,
    /// The checksum of its content.
    pub crc: u32,
}

const END: u32 = 0x06054b50;
const END_64: u32 = 0x06064b50;
const LOCATOR_64: u32 = 0x07064b50;
const CENTRAL: u32 = 0x02014b50;
const LOCAL: u32 = 0x04034b50;
const END_SIZE: usize = 22;
const LOCATOR_64_SIZE: usize = 20;
const END_64_SIZE: usize = 56;
const CENTRAL_SIZE: usize = 46;
const LOCAL_SIZE: usize = 30;
/// The end record can be followed by a comment this long.
const COMMENT_MAX: usize = 0xffff;
/// Stands for a number that is kept in the zip64 fields instead.
const IN_64: u64 = 0xffffffff;
const IN_64_SHORT: u64 = 0xffff;
const EXTRA_64: u16 = 1;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const LOCKED_FLAG: u16 = 1;
/// The biggest file that is unpacked into memory.
const MOST: u64 = 4 << 30;

fn broken() -> String {
    "This zip is damaged or is not a zip".into()
}
fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u16_at(b, i) as u32 | (u16_at(b, i + 2) as u32) << 16
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u32_at(b, i) as u64 | (u32_at(b, i + 4) as u64) << 32
}

/// Everything in the zip except folders.
pub fn list(from: &dyn Source) -> Res<Vec<Entry>> {
    let size = from.size()?;
    let tail_size = ((END_SIZE + LOCATOR_64_SIZE + COMMENT_MAX) as u64).min(size);
    let t = from.read(size - tail_size, tail_size)?;
    let end = (0..(t.len() + 1).saturating_sub(END_SIZE)).rev().find(|&i| u32_at(&t, i) == END).ok_or_else(broken)?;
    let (mut count, mut length, mut start) = (u16_at(&t, end + 10) as u64, u32_at(&t, end + 12) as u64, u32_at(&t, end + 16) as u64);
    if (count == IN_64_SHORT || length == IN_64 || start == IN_64) && end >= LOCATOR_64_SIZE && u32_at(&t, end - LOCATOR_64_SIZE) == LOCATOR_64 {
        let e = from.read(u64_at(&t, end - LOCATOR_64_SIZE + 8), END_64_SIZE as u64)?;
        if e.len() < END_64_SIZE || u32_at(&e, 0) != END_64 {
            return Err(broken());
        }
        (count, length, start) = (u64_at(&e, 32), u64_at(&e, 40), u64_at(&e, 48));
    }
    if start.checked_add(length).is_none_or(|end| end > size) {
        return Err(broken());
    }
    entries(&from.read(start, length)?, count)
}

fn entries(d: &[u8], count: u64) -> Res<Vec<Entry>> {
    let mut out = Vec::new();
    let mut p = 0;
    for _ in 0..count {
        if p + CENTRAL_SIZE > d.len() || u32_at(d, p) != CENTRAL {
            return Err(broken());
        }
        let [name, extra, comment] = [28, 30, 32].map(|k| u16_at(d, p + k) as usize);
        let from = p + CENTRAL_SIZE + name;
        let next = from + extra + comment;
        if next > d.len() {
            return Err(broken());
        }
        let path = String::from_utf8_lossy(&d[p + CENTRAL_SIZE..from]).replace('\\', "/");
        let mut path = path.as_str();
        while let Some(rest) = path.strip_prefix("./").or(path.strip_prefix('/')) {
            path = rest;
        }
        let mut e = Entry {
            path: path.into(),
            locked: u16_at(d, p + 8) & LOCKED_FLAG != 0,
            method: u16_at(d, p + 10),
            crc: u32_at(d, p + 16),
            packed: u32_at(d, p + 20) as u64,
            size: u32_at(d, p + 24) as u64,
            at: u32_at(d, p + 42) as u64,
        };
        widen(&mut e, &d[from..from + extra]);
        if !path.is_empty() && !path.ends_with('/') {
            out.push(e);
        }
        p = next;
    }
    Ok(out)
}

/// Takes the numbers that did not fit in 32 bits from the zip64 field: only those that are missing are in it, in this order.
fn widen(e: &mut Entry, extra: &[u8]) {
    let mut p = 0;
    while p + 4 <= extra.len() {
        let next = p + 4 + u16_at(extra, p + 2) as usize;
        if u16_at(extra, p) == EXTRA_64 {
            let mut at = p + 4;
            for x in [&mut e.size, &mut e.packed, &mut e.at] {
                if *x == IN_64 && at + 8 <= extra.len() {
                    *x = u64_at(extra, at);
                    at += 8;
                }
            }
            return;
        }
        p = next;
    }
}

/// The content of one file in the zip.
pub fn read(from: &dyn Source, e: &Entry) -> Res<Vec<u8>> {
    if e.locked {
        return Err("This zip is locked with a password, which Facet cannot open".into());
    }
    if e.method != STORED && e.method != DEFLATED {
        return Err("This zip is packed in a way that Facet cannot read".into());
    }
    if e.size > MOST {
        return Err("This file is too big to open".into());
    }
    let h = from.read(e.at, LOCAL_SIZE as u64)?;
    if h.len() < LOCAL_SIZE || u32_at(&h, 0) != LOCAL {
        return Err(broken());
    }
    let data = from.read(e.at + LOCAL_SIZE as u64 + u16_at(&h, 26) as u64 + u16_at(&h, 28) as u64, e.packed)?;
    let out = match e.method {
        STORED => data,
        _ => {
            // Unpacks no more than the size it claims, whatever the zip really holds.
            let mut out = Vec::new();
            DeflateDecoder::new(&data[..]).take(e.size + 1).read_to_end(&mut out).map_err(|_| broken())?;
            out
        }
    };
    if out.len() as u64 != e.size {
        return Err(broken());
    }
    Ok(out)
}

/// Every file of a small zip that is in memory, by its path in lower case.
pub fn open(b: &[u8]) -> Res<Vec<(String, Vec<u8>)>> {
    list(&b)?.iter().map(|e| Ok((e.path.to_lowercase(), read(&b, e)?))).collect()
}
