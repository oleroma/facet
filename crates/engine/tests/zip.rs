//! Reading zip files.

use facet_engine::zip::*;
use flate2::{Compression, Crc, write::DeflateEncoder};
use std::io::Write;

#[derive(Default)]
struct How {
    /// Puts the numbers in the zip64 fields.
    wide: bool,
    flags: u16,
    comment: &'static str,
}

/// A zip of these files, as programs write it.
fn zip(list: &[(&str, &str)], how: How) -> Vec<u8> {
    let u16s = |n: &[u16]| n.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let u32s = |n: &[u32]| n.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let u64s = |n: &[usize]| n.iter().flat_map(|x| (*x as u64).to_le_bytes()).collect::<Vec<u8>>();
    let (mut local, mut central) = (Vec::new(), Vec::new());
    for (name, body) in list {
        let raw = body.as_bytes();
        let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
        e.write_all(raw).unwrap();
        let packed = e.finish().unwrap();
        let (method, data) = if packed.len() < raw.len() { (8, packed) } else { (0, raw.to_vec()) };
        let mut crc = Crc::new();
        crc.update(raw);
        let (at, name, crc) = (local.len(), name.as_bytes(), crc.sum());
        let (small, big) = (data.len() as u32, raw.len() as u32);
        local.extend(
            [u32s(&[0x04034b50]), u16s(&[20, how.flags, method, 0, 0]), u32s(&[crc, small, big]), u16s(&[name.len() as u16, 3]), name.to_vec(), b"xyz".to_vec(), data.clone()]
                .concat(),
        );
        let extra = if how.wide { [u16s(&[1, 24]), u64s(&[raw.len(), data.len(), at])].concat() } else { vec![] };
        let sizes = if how.wide { [u32::MAX; 2] } else { [small, big] };
        central.extend(
            [
                u32s(&[0x02014b50]),
                u16s(&[20, 20, how.flags, method, 0, 0]),
                u32s(&[crc]),
                u32s(&sizes),
                u16s(&[name.len() as u16, extra.len() as u16, 0, 0, 0]),
                u32s(&[0, if how.wide { u32::MAX } else { at as u32 }]),
                name.to_vec(),
                extra,
            ]
            .concat(),
        );
    }
    let (at, size, count) = (local.len(), central.len(), list.len());
    let end64 = if how.wide {
        [u32s(&[0x06064b50]), u64s(&[44]), u16s(&[45, 45]), u32s(&[0, 0]), u64s(&[count, count, size, at]), u32s(&[0x07064b50, 0]), u64s(&[at + size]), u32s(&[1])].concat()
    } else {
        vec![]
    };
    let (n, end) = if how.wide { (u16::MAX, [u32::MAX; 2]) } else { (count as u16, [size as u32, at as u32]) };
    [local, central, end64, u32s(&[0x06054b50]), u16s(&[0, 0, n, n]), u32s(&end), u16s(&[how.comment.len() as u16]), how.comment.as_bytes().to_vec()].concat()
}

fn long() -> String {
    "solid ".repeat(500)
}

#[test]
fn reads_packed_and_plain_files() {
    for how in [How::default(), How { wide: true, ..How::default() }, How { comment: "made by CI", ..How::default() }] {
        let z = zip(&[("a/long.stl", &long()), ("a\\b\\é.stl", "x"), ("empty/", "")], how);
        let l = list(&&z[..]).unwrap();
        assert_eq!(l.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["a/long.stl", "a/b/é.stl"]);
        assert_eq!(read(&&z[..], &l[0]).unwrap(), long().as_bytes());
        assert_eq!(read(&&z[..], &l[1]).unwrap(), b"x");
    }
}

#[test]
fn says_what_is_wrong_with_a_zip_it_cannot_read() {
    assert!(list(&&b"solid cube"[..]).unwrap_err().contains("not a zip"));
    let cut = zip(&[("a.stl", &long())], How::default());
    assert!(list(&&cut[20..]).unwrap_err().contains("damaged"));
    let locked = zip(&[("a.stl", &long())], How { flags: 1, ..How::default() });
    assert!(read(&&locked[..], &list(&&locked[..]).unwrap()[0]).unwrap_err().contains("password"));
}

#[test]
fn never_unpacks_more_than_a_file_says_it_holds() {
    let z = zip(&[("a.stl", &long())], How::default());
    let e = list(&&z[..]).unwrap().remove(0);
    for size in [100, e.size + 1] {
        assert!(read(&&z[..], &Entry { size, ..e.clone() }).unwrap_err().contains("damaged"));
    }
}
