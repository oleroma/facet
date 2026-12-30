//! Small helpers for the formats written in XML.

use crate::parse::Res;
use crate::vec::*;
use roxmltree::{Document, Node, ParsingOptions};

pub fn document(text: &str) -> Res<Document<'_>> {
    // Entities could make a small file huge, so none are followed.
    let how = ParsingOptions { allow_dtd: false, ..ParsingOptions::default() };
    Document::parse_with_options(text.trim_start_matches('\u{feff}'), how).map_err(|e| format!("This file is damaged: {e}"))
}

pub fn text_of(b: &[u8]) -> String {
    const UTF16_LE: &[u8] = &[0xff, 0xfe];
    match b.strip_prefix(UTF16_LE) {
        Some(b) => String::from_utf16_lossy(&b.chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(b).into_owned(),
    }
}

pub fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}
pub fn children<'a, 'i: 'a>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| c.tag_name().name() == name)
}
pub fn find<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| c.tag_name().name() == name)
}
/// An attribute whatever its namespace.
pub fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}
pub fn number<T: std::str::FromStr>(n: Node, name: &str) -> Option<T> {
    attr(n, name)?.trim().parse().ok()
}
pub fn numbers<T: std::str::FromStr + Default>(s: &str) -> Vec<T> {
    s.split_ascii_whitespace().map(|x| x.parse().unwrap_or_default()).collect()
}
pub fn text<'a>(n: Node<'a, '_>) -> &'a str {
    n.text().unwrap_or("")
}
/// The first three of these numbers.
pub fn v3(n: &[f64]) -> V3 {
    [0, 1, 2].map(|k| n.get(k).copied().unwrap_or(0.))
}
