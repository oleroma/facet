//! PLY files, as text or binary.

use super::*;
use crate::polygon::triangles;

#[derive(Clone, Copy)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Kind {
    fn of(s: &str) -> Res<Kind> {
        Ok(match s {
            "char" | "int8" => Kind::I8,
            "uchar" | "uint8" => Kind::U8,
            "short" | "int16" => Kind::I16,
            "ushort" | "uint16" => Kind::U16,
            "int" | "int32" => Kind::I32,
            "uint" | "uint32" => Kind::U32,
            "float" | "float32" => Kind::F32,
            "double" | "float64" => Kind::F64,
            _ => return Err(format!("This PLY file holds numbers of an unknown kind, {s}")),
        })
    }
    /// The highest value of whole numbers, which stand for 0 to 1 in colours.
    fn full(self) -> f64 {
        match self {
            Kind::I8 | Kind::U8 => u8::MAX as f64,
            Kind::I16 | Kind::U16 => u16::MAX as f64,
            Kind::I32 | Kind::U32 => u32::MAX as f64,
            Kind::F32 | Kind::F64 => 1.,
        }
    }
}

struct Property {
    name: String,
    kind: Kind,
    /// The kind of its length, for a list.
    list: Option<Kind>,
}

struct Element {
    name: String,
    count: usize,
    properties: Vec<Property>,
}

enum Form {
    Text,
    Little,
    Big,
}

struct Values<'a> {
    b: &'a [u8],
    i: usize,
    form: Form,
}

impl Values<'_> {
    fn next(&mut self, k: Kind) -> Res<f64> {
        if let Form::Text = self.form {
            let from = self.i + self.b[self.i..].iter().take_while(|c| c.is_ascii_whitespace()).count();
            let n = self.b[from..].iter().take_while(|c| !c.is_ascii_whitespace()).count();
            if n == 0 {
                return Err(short());
            }
            self.i = from + n;
            return Ok(std::str::from_utf8(&self.b[from..self.i]).ok().and_then(|s| s.parse().ok()).unwrap_or(0.));
        }
        macro_rules! take {
            ($t:ty) => {{
                const N: usize = size_of::<$t>();
                let b: [u8; N] = self.b.get(self.i..self.i + N).ok_or_else(short)?.try_into().unwrap();
                self.i += N;
                if let Form::Big = self.form { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }
            }};
        }
        Ok(match k {
            Kind::I8 => take!(i8) as f64,
            Kind::U8 => take!(u8) as f64,
            Kind::I16 => take!(i16) as f64,
            Kind::U16 => take!(u16) as f64,
            Kind::I32 => take!(i32) as f64,
            Kind::U32 => take!(u32) as f64,
            Kind::F32 => take!(f32) as f64,
            Kind::F64 => take!(f64),
        })
    }
}

fn short() -> String {
    "This PLY file is incomplete".into()
}

fn header(b: &[u8]) -> Res<(Vec<Element>, Values<'_>)> {
    const END: &[u8] = b"end_header";
    if !b.starts_with(b"ply") {
        return Err("This is not a valid PLY file".into());
    }
    let end = b.windows(END.len()).position(|w| w == END).ok_or_else(short)?;
    let start = end + b[end..].iter().position(|&c| c == b'\n').ok_or_else(short)? + 1;
    let (mut elements, mut form) = (Vec::<Element>::new(), Form::Text);
    for line in String::from_utf8_lossy(&b[..end]).lines() {
        let w: Vec<&str> = line.split_ascii_whitespace().collect();
        match w[..] {
            ["format", "binary_little_endian", ..] => form = Form::Little,
            ["format", "binary_big_endian", ..] => form = Form::Big,
            ["element", name, count, ..] => elements.push(Element { name: name.into(), count: count.parse().map_err(|_| short())?, properties: vec![] }),
            ["property", "list", length, kind, name, ..] => {
                let e = elements.last_mut().ok_or_else(short)?;
                e.properties.push(Property { name: name.into(), kind: Kind::of(kind)?, list: Some(Kind::of(length)?) });
            }
            ["property", kind, name, ..] => elements.last_mut().ok_or_else(short)?.properties.push(Property { name: name.into(), kind: Kind::of(kind)?, list: None }),
            _ => {}
        }
    }
    Ok((elements, Values { b, i: start, form }))
}

/// What a number of a vertex is, as a place in its row.
fn place(name: &str) -> Option<usize> {
    const ROW: [&[&str]; ROW_SIZE] = [
        &["x", "px", "posx"],
        &["y", "py", "posy"],
        &["z", "pz", "posz"],
        &["nx", "normalx"],
        &["ny", "normaly"],
        &["nz", "normalz"],
        &["red", "diffuse_red", "r", "diffuse_r"],
        &["green", "diffuse_green", "g", "diffuse_g"],
        &["blue", "diffuse_blue", "b", "diffuse_b"],
    ];
    ROW.iter().position(|names| names.contains(&name))
}
const ROW_SIZE: usize = 9;
const NORMAL: usize = 3;
const COLOR: usize = 6;

pub fn read(b: &[u8]) -> Res<Build> {
    let (elements, mut v) = header(b)?;
    let mut p = Piece::default();
    for e in &elements {
        match e.name.as_str() {
            "vertex" => vertices(e, &mut v, &mut p)?,
            _ => faces(e, &mut v, &mut p)?,
        }
    }
    let mut out = Build::default();
    let color = if p.color.is_empty() { PLAIN } else { WHITE };
    p.material = out.material(Material { color, ..Material::default() });
    out.add(&p, &crate::vec::IDENTITY);
    Ok(out)
}

fn vertices(e: &Element, v: &mut Values, p: &mut Piece) -> Res<()> {
    let places: Vec<Option<usize>> = e.properties.iter().map(|q| place(&q.name)).collect();
    let has = |k: usize| places.contains(&Some(k));
    let (normals, colors) = (has(NORMAL), has(COLOR));
    for _ in 0..e.count {
        let mut row = [0f64; ROW_SIZE];
        for (q, at) in e.properties.iter().zip(&places) {
            let count = match q.list {
                Some(length) => v.next(length)? as usize,
                None => 1,
            };
            for _ in 0..count {
                let x = v.next(q.kind)?;
                if let Some(k) = *at {
                    row[k] = if k >= COLOR { x / q.kind.full() } else { x };
                }
            }
        }
        let r = row.map(|x| x as f32);
        p.pos.extend(&r[..NORMAL]);
        if normals {
            p.nrm.extend(&r[NORMAL..COLOR]);
        }
        if colors {
            p.color.push(from_srgb([r[6], r[7], r[8]]));
        }
    }
    Ok(())
}

fn faces(e: &Element, v: &mut Values, p: &mut Piece) -> Res<()> {
    let mut list: Vec<u32> = Vec::new();
    for _ in 0..e.count {
        for q in &e.properties {
            let Some(length) = q.list else {
                v.next(q.kind)?;
                continue;
            };
            let count = v.next(length)? as usize;
            list.clear();
            for _ in 0..count {
                list.push(v.next(q.kind)? as u32);
            }
            if e.name == "face" && matches!(q.name.as_str(), "vertex_indices" | "vertex_index") {
                if list.iter().any(|&i| i as usize >= p.vertices()) {
                    return Err("This PLY file refers to missing vertices".into());
                }
                p.index.extend(triangles(&p.pos, &list).into_iter().flatten().map(|k| list[k]));
            }
        }
    }
    Ok(())
}
