//! Fast parsers for the formats that carry plain triangles.

use crate::mesh::Flat;
use crate::polygon::triangles;

pub type Res<T> = Result<T, String>;

const STL_HEAD: usize = 84;
const STL_FACE: usize = 50;

pub fn stl(b: &[u8]) -> Res<Flat> {
    let n = b.len();
    if n >= STL_HEAD {
        let faces = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        let size = STL_HEAD + faces * STL_FACE;
        // Trust the length over the "solid" prefix: many binary files start with it too.
        if size == n || (faces > 0 && size < n && !looks_ascii(b)) {
            return Ok(binary_stl(b, faces));
        }
    }
    if looks_ascii(b) {
        return Ok(ascii_stl(b));
    }
    if n < STL_HEAD {
        return Err("This STL file is incomplete".into());
    }
    Ok(binary_stl(b, (n - STL_HEAD) / STL_FACE))
}

fn looks_ascii(b: &[u8]) -> bool {
    let head = b[..b.len().min(1024)].to_ascii_lowercase();
    let from = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&head).trim_ascii_start();
    let has = |w: &[u8]| head.windows(w.len()).any(|x| x == w);
    from.starts_with(b"solid") && (has(b"facet") || has(b"endsolid") || b.len() < STL_HEAD)
}

fn binary_stl(b: &[u8], faces: usize) -> Flat {
    let mut pos = Vec::with_capacity(faces * 9);
    for f in b[STL_HEAD..].chunks_exact(STL_FACE).take(faces) {
        pos.extend(f[12..48].chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])));
    }
    Flat { index: iota(pos.len() / 3), pos, nrm: None }
}

fn ascii_stl(b: &[u8]) -> Flat {
    let mut c = Cursor::new(b);
    let mut pos = Vec::new();
    // Look for "vertex" and read the three numbers behind it.
    while c.i < b.len() {
        c.space();
        let word = c.bytes();
        if word.eq_ignore_ascii_case(b"vertex") {
            pos.extend([c.num(), c.num(), c.num()].map(|x| x as f32));
        } else if word.len() >= 5 && word[word.len() - 5..].eq_ignore_ascii_case(b"solid") {
            // The name behind "solid" may hold any word.
            c.line();
        }
    }
    pos.truncate(pos.len() / 9 * 9);
    Flat { index: iota(pos.len() / 3), pos, nrm: None }
}

pub fn iota(n: usize) -> Vec<u32> {
    (0..n as u32).collect()
}

/// Walks through a text file.
pub struct Cursor<'a> {
    pub b: &'a [u8],
    pub i: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Cursor { b, i: 0 }
    }
    /// The byte here, or a line end after the last one.
    pub fn peek(&self) -> u8 {
        self.after(0)
    }
    fn after(&self, k: usize) -> u8 {
        self.b.get(self.i + k).copied().unwrap_or(b'\n')
    }
    /// Skips blanks on this line.
    fn blank(&mut self) {
        while matches!(self.peek(), b' ' | b'\t') {
            self.i += 1;
        }
    }
    /// Skips blanks and line ends.
    fn space(&mut self) {
        while self.i < self.b.len() && self.b[self.i] <= b' ' {
            self.i += 1;
        }
    }
    fn end_of_line(&self) -> bool {
        matches!(self.peek(), b'\n' | b'\r' | b'#')
    }
    /// Goes to the start of the next line.
    fn line(&mut self) {
        self.i += self.b[self.i.min(self.b.len())..].iter().position(|&c| c == b'\n').map_or(self.b.len(), |n| n + 1);
    }
    /// What there is up to the next blank.
    fn bytes(&mut self) -> &'a [u8] {
        let from = self.i.min(self.b.len());
        while self.i < self.b.len() && self.b[self.i] > b' ' {
            self.i += 1;
        }
        &self.b[from..self.i.max(from)]
    }
    /// Decimal number, exact to f32 for anything an exporter writes. 0 for what is none.
    fn num(&mut self) -> f64 {
        self.space();
        let from = self.i;
        let neg = self.peek() == b'-';
        if neg || self.peek() == b'+' {
            self.i += 1;
        }
        let digits_from = self.i;
        let (mut m, mut digits, mut exp) = (0f64, 0, 0i32);
        /// An f64 holds no more digits.
        const DIGITS: usize = 17;
        while self.peek().is_ascii_digit() {
            if digits < DIGITS {
                m = m * 10. + (self.peek() - b'0') as f64;
                digits += (m > 0.) as usize;
            } else {
                exp += 1;
            }
            self.i += 1;
        }
        if self.peek() == b'.' {
            self.i += 1;
            while self.peek().is_ascii_digit() {
                if digits < DIGITS {
                    m = m * 10. + (self.peek() - b'0') as f64;
                    exp -= 1;
                    digits += (m > 0.) as usize;
                }
                self.i += 1;
            }
        }
        if self.i == digits_from {
            self.i = from;
            self.bytes();
            return 0.;
        }
        if matches!(self.peek(), b'e' | b'E') {
            self.i += 1;
            let down = self.peek() == b'-';
            if down || self.peek() == b'+' {
                self.i += 1;
            }
            let mut e = 0i32;
            while self.peek().is_ascii_digit() {
                e = e.saturating_mul(10).saturating_add((self.peek() - b'0') as i32);
                self.i += 1;
            }
            exp = exp.saturating_add(if down { -e } else { e });
        }
        let v = match exp {
            0 => m,
            1.. => m * 10f64.powi(exp),
            // Dividing by an exact power of ten rounds once, multiplying by a tenth twice.
            _ => m / 10f64.powi(-exp),
        };
        if neg { -v } else { v }
    }
    fn int(&mut self) -> i64 {
        let neg = self.peek() == b'-';
        if neg {
            self.i += 1;
        }
        let mut v = 0i64;
        while self.peek().is_ascii_digit() {
            v = v.wrapping_mul(10).wrapping_add((self.peek() - b'0') as i64);
            self.i += 1;
        }
        if neg { -v } else { v }
    }
    /// The rest of this line.
    fn rest(&mut self) -> String {
        self.blank();
        let from = self.i.min(self.b.len());
        while !matches!(self.peek(), b'\n' | b'\r') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[from..self.i.max(from)]).trim().to_string()
    }
}

#[derive(Debug, PartialEq, Clone, Default)]
pub struct ObjGroup {
    pub material: String,
    /// The first corner and how many.
    pub start: usize,
    pub count: usize,
}

#[derive(Default)]
pub struct Obj {
    pub flat: Flat,
    pub uv: Option<Vec<[f32; 2]>>,
    pub color: Option<Vec<[f32; 3]>>,
    pub groups: Vec<ObjGroup>,
    pub mtllib: Option<String>,
}

/// One corner of a face: its place in the lists of positions, texture places and normals. None where the file names none.
#[derive(Clone, Copy)]
struct Corner {
    v: i64,
    t: Option<usize>,
    n: Option<usize>,
}

pub fn obj(b: &[u8]) -> Res<Obj> {
    let mut c = Cursor::new(b);
    let (mut v, mut vt, mut vn): (Vec<f32>, Vec<[f32; 2]>, Vec<f32>) = Default::default();
    let mut colors: Vec<[f32; 3]> = Vec::new();
    let mut corners: Vec<Corner> = Vec::new();
    let mut mtllib = None;
    let mut groups = vec![ObjGroup::default()];
    let mut face: Vec<Corner> = Vec::new();
    const WHITE: [f32; 3] = [1.; 3];
    while c.i < b.len() {
        c.blank();
        match (c.peek(), c.after(1)) {
            (b'v', x) if x <= b' ' => {
                c.i += 1;
                v.extend([c.num(), c.num(), c.num()].map(|x| x as f32));
                c.blank();
                let mut more = Vec::new();
                while !c.end_of_line() && more.len() < 4 {
                    more.push(c.num() as f32);
                    c.blank();
                }
                // One number more is a weight, three are a colour.
                if let [r, g, b, ..] = more[..] {
                    colors.resize(v.len() / 3 - 1, WHITE);
                    colors.push([r, g, b]);
                }
            }
            (b'v', b't') => {
                c.i += 2;
                let x = c.num() as f32;
                c.blank();
                vt.push([x, if c.end_of_line() { 0. } else { c.num() as f32 }]);
            }
            (b'v', b'n') => {
                c.i += 2;
                vn.extend([c.num(), c.num(), c.num()].map(|x| x as f32));
            }
            (b'f', x) if x <= b' ' => {
                c.i += 1;
                face.clear();
                loop {
                    c.blank();
                    if c.end_of_line() {
                        break;
                    }
                    if c.peek() == b'\\' {
                        c.line();
                        continue;
                    }
                    let from = c.i;
                    let (i, mut t, mut n) = (c.int(), 0, 0);
                    if c.peek() == b'/' {
                        c.i += 1;
                        if c.peek() != b'/' {
                            t = c.int();
                        }
                        if c.peek() == b'/' {
                            c.i += 1;
                            n = c.int();
                        }
                    }
                    if c.i == from {
                        c.i += 1;
                        continue;
                    }
                    // Counted from 1, or back from the last one so far.
                    let place = |i: i64, len: usize| if i < 0 { len as i64 + i } else { i - 1 };
                    let some = |i: i64| usize::try_from(i).ok();
                    face.push(Corner { v: place(i, v.len() / 3), t: some(place(t, vt.len())), n: some(place(n, vn.len() / 3)) });
                }
                let known = v.len() / 3;
                let ids: Vec<u32> = face.iter().filter_map(|k| u32::try_from(k.v).ok().filter(|&x| (x as usize) < known)).collect();
                if ids.len() == face.len() {
                    corners.extend(triangles(&v, &ids).into_iter().flatten().map(|j| face[j]));
                } else {
                    // Vertices may still follow; whether they do is checked at the end.
                    corners.extend((2..face.len()).flat_map(|k| [face[0], face[k - 1], face[k]]));
                }
            }
            (b'u', b's') => {
                c.bytes();
                let material = c.rest();
                let last = groups.last_mut().expect("there is always one group");
                last.count = corners.len() - last.start;
                if last.count > 0 {
                    groups.push(ObjGroup { material, start: corners.len(), count: 0 });
                } else {
                    last.material = material;
                }
            }
            (b'm', b't') => {
                c.bytes();
                mtllib = Some(c.rest());
            }
            _ => {}
        }
        c.line();
    }
    let last = groups.last_mut().expect("there is always one group");
    last.count = corners.len() - last.start;
    groups.retain(|g| g.count > 0);
    let n_v = v.len() / 3;
    if corners.iter().any(|k| k.v < 0 || k.v as usize >= n_v) {
        return Err("This OBJ file refers to vertices it does not contain".into());
    }
    if !colors.is_empty() {
        colors.resize(n_v, WHITE);
    }
    let nrm = corners
        .iter()
        .any(|k| k.n.is_some())
        .then(|| corners.iter().flat_map(|k| k.n.and_then(|n| vn.get(n * 3..n * 3 + 3)).map_or([0.; 3], |n| [n[0], n[1], n[2]])).collect::<Vec<f32>>());
    let uv = corners.iter().any(|k| k.t.is_some()).then(|| corners.iter().map(|k| k.t.and_then(|t| vt.get(t)).copied().unwrap_or_default()).collect::<Vec<_>>());
    let color = (!colors.is_empty()).then(|| corners.iter().map(|k| colors[k.v as usize]).collect::<Vec<_>>());
    let flat = if nrm.is_none() && uv.is_none() && color.is_none() {
        Flat { index: corners.iter().map(|k| k.v as u32).collect(), pos: v, nrm }
    } else {
        Flat { pos: corners.iter().flat_map(|k| [0, 1, 2].map(|i| v[k.v as usize * 3 + i])).collect(), index: iota(corners.len()), nrm }
    };
    Ok(Obj { flat, uv, color, groups, mtllib })
}

pub fn off(b: &[u8]) -> Res<Flat> {
    let text = String::from_utf8_lossy(b);
    let lines: Vec<&str> = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()).collect();
    let mut words = lines.iter().flat_map(|l| l.split_whitespace()).peekable();
    let bad = || "This OFF file is incomplete".to_string();
    let first = *words.peek().ok_or_else(bad)?;
    // The head says what else each vertex has: C for colours, N for normals. The first number may follow it at once.
    let head = first.find("OFF").map(|i| (&first[..i], &first[i + 3..]));
    if head.is_some() {
        words.next();
    }
    let (kinds, glued) = head.unwrap_or(("", ""));
    let extra = if kinds.contains('C') { 4 } else { 0 } + if kinds.contains('N') { 3 } else { 0 };
    let mut nums = (!glued.is_empty()).then_some(glued).into_iter().chain(words).map(|w| w.parse::<f64>().unwrap_or(f64::NAN));
    let mut next = || nums.next().ok_or_else(bad);
    let (n_v, n_f) = (next()? as usize, next()? as usize);
    next()?;
    let mut pos = Vec::new();
    for _ in 0..n_v {
        for _ in 0..3 {
            pos.push(next()? as f32);
        }
        for _ in 0..extra {
            next()?;
        }
    }
    let mut index = Vec::new();
    // Faces may carry trailing colours, so walk by lines for them.
    for l in &lines[lines.len().saturating_sub(n_f)..] {
        let nums: Vec<f64> = l.split_whitespace().map(|w| w.parse().unwrap_or(-1.)).collect();
        let count = nums[0].max(0.) as usize;
        let v: Vec<u32> = nums
            .iter()
            .skip(1)
            .take(count)
            .map(|&x| if x >= 0. && x < n_v as f64 { Ok(x as u32) } else { Err("This OFF file refers to vertices it does not contain".to_string()) })
            .collect::<Res<_>>()?;
        index.extend(triangles(&pos, &v).into_iter().flatten().map(|k| v[k]));
    }
    Ok(Flat { pos, index, nrm: None })
}
