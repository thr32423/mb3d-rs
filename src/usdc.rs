//! USD's binary layer format ("crate", .usdc, version 0.8.0): the specs of
//! a layer (prims, attributes, relationships) and their fields, as
//! OpenUSD lays them out.  Only what a mesh with a material needs.  The
//! LZ4 blocks of the format hold their bytes as plain literals (valid LZ4,
//! not smaller); the integer lists are coded as the format does, by
//! differences, which makes the triangles' vertex numbers about half as big.

use std::collections::HashMap;

/// What a spec is (`SdfSpecType`).
#[derive(Clone, Copy)]
pub enum Spec {
    Attribute = 1,
    Prim = 6,
    PseudoRoot = 7,
    Relationship = 8,
}

/// A field's value.
pub enum Val<'a> {
    Bool(bool),
    Float(f32),
    /// (written as a float when it is one exactly)
    Double(f64),
    Token(&'a str),
    Str(&'a str),
    Asset(&'a str),
    /// `def`
    SpecifierDef,
    /// uniform (true) or varying
    Uniform(bool),
    Vec3f([f32; 3]),
    Vec3d([f64; 3]),
    /// a list of tokens (`primChildren`, `properties`)
    Tokens(Vec<&'a str>),
    /// an array value of tokens (`token[]`)
    TokenArray(Vec<&'a str>),
    /// `prepend apiSchemas = [...]`
    PrependTokens(Vec<&'a str>),
    /// a connection's or a relationship's targets
    Paths(Vec<&'a str>),
    Ints(&'a [i32]),
    Vec2fs(&'a [[f32; 2]]),
    Vec3fs(&'a [[f32; 3]]),
}

// (the value types of the format)
const T_BOOL: u64 = 1;
const T_INT: u64 = 3;
const T_FLOAT: u64 = 8;
const T_DOUBLE: u64 = 9;
const T_STRING: u64 = 10;
const T_TOKEN: u64 = 11;
const T_ASSET: u64 = 12;
const T_VEC2F: u64 = 20;
const T_VEC3D: u64 = 23;
const T_VEC3F: u64 = 24;
const T_TOKEN_LIST_OP: u64 = 32;
const T_PATH_LIST_OP: u64 = 34;
const T_TOKEN_VECTOR: u64 = 41;
const T_SPECIFIER: u64 = 42;
const T_VARIABILITY: u64 = 44;

const ARRAY: u64 = 1 << 63;
const INLINED: u64 = 1 << 62;
const COMPRESSED: u64 = 1 << 61;

fn rep(t: u64, payload: u64) -> u64 {
    t << 48 | (payload & ((1 << 48) - 1))
}

/// LZ4 framed as OpenUSD's TfFastCompression: one chunk, its bytes as
/// literals.
fn fast_compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 255 + 16);
    out.push(0);
    let n = data.len();
    if n < 15 {
        out.push((n as u8) << 4);
    } else {
        out.push(0xF0);
        let mut rest = n - 15;
        while rest >= 255 {
            out.push(255);
            rest -= 255;
        }
        out.push(rest as u8);
    }
    out.extend_from_slice(data);
    out
}

/// OpenUSD's integer coding: the differences to the previous number, the
/// most common one written once, 2 bits per number saying how many bytes
/// it takes (0: the common one, 1, 2 or 4), then those bytes; compressed.
fn compress_ints(v: &[i32]) -> Vec<u8> {
    if v.is_empty() {
        return Vec::new();
    }
    let mut diffs = Vec::with_capacity(v.len());
    let mut prev = 0i32;
    for &x in v {
        diffs.push(x.wrapping_sub(prev));
        prev = x;
    }
    let mut counts: HashMap<i32, usize> = HashMap::new();
    let mut common = (0i32, 0usize);
    for &d in &diffs {
        let c = counts.entry(d).or_insert(0);
        *c += 1;
        if *c > common.1 || (*c == common.1 && d > common.0) {
            common = (d, *c);
        }
    }
    let common = common.0;
    let mut codes = vec![0u8; (v.len() * 2).div_ceil(8)];
    let mut ints = Vec::with_capacity(v.len() * 2);
    for (i, &d) in diffs.iter().enumerate() {
        let code = if d == common {
            0
        } else if let Ok(b) = i8::try_from(d) {
            ints.extend(b.to_le_bytes());
            1
        } else if let Ok(h) = i16::try_from(d) {
            ints.extend(h.to_le_bytes());
            2
        } else {
            ints.extend(d.to_le_bytes());
            3
        };
        codes[i / 4] |= code << (2 * (i % 4));
    }
    let mut raw = Vec::with_capacity(4 + codes.len() + ints.len());
    raw.extend(common.to_le_bytes());
    raw.extend(codes);
    raw.extend(ints);
    fast_compress(&raw)
}

/// A layer being written: add its specs, then [`Crate::finish`].
pub struct Crate {
    out: Vec<u8>,
    tokens: Vec<String>,
    token_of: HashMap<String, u32>,
    /// the strings: their tokens
    strings: Vec<u32>,
    paths: Vec<String>,
    path_of: HashMap<String, u32>,
    fields: Vec<(u32, u64)>,
    field_of: HashMap<(u32, u64), u32>,
    field_sets: Vec<u32>,
    specs: Vec<(u32, u32, u32)>,
}

impl Default for Crate {
    fn default() -> Self {
        Self::new()
    }
}

impl Crate {
    pub fn new() -> Crate {
        let mut c = Crate {
            // (the bootstrap header, written at the end)
            out: vec![0; 88],
            tokens: Vec::new(),
            token_of: HashMap::new(),
            strings: Vec::new(),
            paths: Vec::new(),
            path_of: HashMap::new(),
            fields: Vec::new(),
            field_of: HashMap::new(),
            field_sets: Vec::new(),
            specs: Vec::new(),
        };
        c.path("/");
        c
    }

    fn token(&mut self, t: &str) -> u32 {
        if let Some(&i) = self.token_of.get(t) {
            return i;
        }
        let i = self.tokens.len() as u32;
        self.tokens.push(t.to_string());
        self.token_of.insert(t.to_string(), i);
        i
    }

    fn string(&mut self, s: &str) -> u32 {
        let t = self.token(s);
        match self.strings.iter().position(|&x| x == t) {
            Some(i) => i as u32,
            None => {
                self.strings.push(t);
                (self.strings.len() - 1) as u32
            }
        }
    }

    /// The parent of a path: "/A/B.c" → "/A/B", "/A/B" → "/A", "/A" → "/".
    fn parent(p: &str) -> &str {
        let cut = p.rfind(['/', '.']).unwrap_or(0);
        if cut == 0 {
            "/"
        } else {
            &p[..cut]
        }
    }

    fn path(&mut self, p: &str) -> u32 {
        if let Some(&i) = self.path_of.get(p) {
            return i;
        }
        if p != "/" {
            self.path(Self::parent(p));
        }
        let i = self.paths.len() as u32;
        self.paths.push(p.to_string());
        self.path_of.insert(p.to_string(), i);
        i
    }

    fn align(&mut self, n: usize) {
        while !self.out.len().is_multiple_of(n) {
            self.out.push(0);
        }
    }

    fn put_u64(&mut self, v: u64) {
        self.out.extend(v.to_le_bytes());
    }

    fn put_index_list(&mut self, ix: &[u32]) {
        self.put_u64(ix.len() as u64);
        for i in ix {
            self.out.extend(i.to_le_bytes());
        }
    }

    fn value(&mut self, v: &Val) -> u64 {
        match v {
            Val::Bool(b) => rep(T_BOOL, *b as u64) | INLINED,
            Val::Float(f) => rep(T_FLOAT, f.to_bits() as u64) | INLINED,
            Val::Double(d) if (*d as f32) as f64 == *d => rep(T_DOUBLE, (*d as f32).to_bits() as u64) | INLINED,
            Val::Double(d) => {
                let at = self.out.len() as u64;
                self.out.extend(d.to_le_bytes());
                rep(T_DOUBLE, at)
            }
            Val::Token(t) => rep(T_TOKEN, self.token(t) as u64) | INLINED,
            Val::Str(s) => rep(T_STRING, self.string(s) as u64) | INLINED,
            Val::Asset(a) => rep(T_ASSET, self.token(a) as u64) | INLINED,
            Val::SpecifierDef => rep(T_SPECIFIER, 0) | INLINED,
            Val::Uniform(u) => rep(T_VARIABILITY, *u as u64) | INLINED,
            Val::Vec3f(v) => {
                let at = self.out.len() as u64;
                for c in v {
                    self.out.extend(c.to_le_bytes());
                }
                rep(T_VEC3F, at)
            }
            Val::Vec3d(v) => {
                let at = self.out.len() as u64;
                for c in v {
                    self.out.extend(c.to_le_bytes());
                }
                rep(T_VEC3D, at)
            }
            Val::Tokens(t) => {
                let ix: Vec<u32> = t.iter().map(|t| self.token(t)).collect();
                let at = self.out.len() as u64;
                self.put_index_list(&ix);
                rep(T_TOKEN_VECTOR, at)
            }
            Val::TokenArray(t) => {
                let ix: Vec<u32> = t.iter().map(|t| self.token(t)).collect();
                self.align(8);
                let at = self.out.len() as u64;
                self.put_index_list(&ix);
                rep(T_TOKEN, at) | ARRAY
            }
            Val::PrependTokens(t) => {
                let ix: Vec<u32> = t.iter().map(|t| self.token(t)).collect();
                let at = self.out.len() as u64;
                // (the list op's header: prepended items)
                self.out.push(1 << 5);
                self.put_index_list(&ix);
                rep(T_TOKEN_LIST_OP, at)
            }
            Val::Paths(p) => {
                let ix: Vec<u32> = p.iter().map(|p| self.path(p)).collect();
                let at = self.out.len() as u64;
                // (explicit, with explicit items)
                self.out.push(1 | 1 << 1);
                self.put_index_list(&ix);
                rep(T_PATH_LIST_OP, at)
            }
            Val::Ints(v) => {
                let at = self.out.len() as u64;
                self.put_u64(v.len() as u64);
                if v.len() < 16 {
                    for x in v.iter() {
                        self.out.extend(x.to_le_bytes());
                    }
                    rep(T_INT, at) | ARRAY
                } else {
                    let c = compress_ints(v);
                    self.put_u64(c.len() as u64);
                    self.out.extend(c);
                    rep(T_INT, at) | ARRAY | COMPRESSED
                }
            }
            Val::Vec2fs(v) => {
                self.align(8);
                let at = self.out.len() as u64;
                self.put_u64(v.len() as u64);
                self.out.reserve(v.len() * 8);
                for p in v.iter() {
                    for c in p {
                        self.out.extend(c.to_le_bytes());
                    }
                }
                rep(T_VEC2F, at) | ARRAY
            }
            Val::Vec3fs(v) => {
                self.align(8);
                let at = self.out.len() as u64;
                self.put_u64(v.len() as u64);
                self.out.reserve(v.len() * 12);
                for p in v.iter() {
                    for c in p {
                        self.out.extend(c.to_le_bytes());
                    }
                }
                rep(T_VEC3F, at) | ARRAY
            }
        }
    }

    /// A spec at `path` ("/" the layer itself, "/A/B" a prim, "/A/B.c" a
    /// property) with its fields.
    pub fn spec(&mut self, path: &str, kind: Spec, fields: &[(&str, Val)]) {
        let p = self.path(path);
        let set = self.field_sets.len() as u32;
        for (name, v) in fields {
            let f = (self.token(name), self.value(v));
            let n = self.fields.len() as u32;
            let i = *self.field_of.entry(f).or_insert(n);
            if i == n {
                self.fields.push(f);
            }
            self.field_sets.push(i);
        }
        self.field_sets.push(u32::MAX);
        self.specs.push((p, set, kind as u32));
    }

    /// The paths as a tree, depth first: each one's index, its last
    /// element's token (negative for a property) and where its next
    /// sibling is (its offset when it has children too, 0 when it has
    /// only a sibling, -1 only children, -2 neither).
    fn path_tree(&mut self) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
        let mut children: Vec<Vec<u32>> = vec![Vec::new(); self.paths.len()];
        for i in 1..self.paths.len() {
            let parent = self.path_of[Self::parent(&self.paths[i])];
            children[parent as usize].push(i as u32);
        }
        let (mut ix, mut el, mut jump) = (Vec::new(), Vec::new(), Vec::new());
        fn walk(c: &mut Crate, children: &[Vec<u32>], siblings: &[u32], ix: &mut Vec<i32>, el: &mut Vec<i32>, jump: &mut Vec<i32>) {
            for (k, &p) in siblings.iter().enumerate() {
                let name = c.paths[p as usize].clone();
                let this = ix.len();
                ix.push(p as i32);
                let (elem, prop) = if p == 0 {
                    (String::new(), false)
                } else {
                    let cut = name.rfind(['/', '.']).unwrap_or(0);
                    (name[cut + 1..].to_string(), name.as_bytes()[cut] == b'.')
                };
                let t = c.token(&elem) as i32;
                el.push(if prop { -t } else { t });
                jump.push(0);
                let kids = &children[p as usize];
                let has_sibling = k + 1 < siblings.len();
                if !kids.is_empty() {
                    walk(c, children, kids, ix, el, jump);
                }
                jump[this] = match (kids.is_empty(), has_sibling) {
                    (false, true) => (ix.len() - this) as i32,
                    (true, true) => 0,
                    (false, false) => -1,
                    (true, false) => -2,
                };
            }
        }
        walk(self, &children, &[0], &mut ix, &mut el, &mut jump);
        (ix, el, jump)
    }

    /// The whole file.
    pub fn finish(mut self) -> Vec<u8> {
        let (pix, pel, pjump) = self.path_tree();
        let mut toc: Vec<(&str, u64, u64)> = Vec::new();
        let mut section = |c: &mut Crate, name: &'static str, write: &dyn Fn(&mut Crate)| {
            let start = c.out.len() as u64;
            write(c);
            toc.push((name, start, c.out.len() as u64 - start));
        };
        section(&mut self, "TOKENS", &|c| {
            let mut data = Vec::new();
            for t in &c.tokens {
                data.extend(t.as_bytes());
                data.push(0);
            }
            c.put_u64(c.tokens.len() as u64);
            c.put_u64(data.len() as u64);
            let z = fast_compress(&data);
            c.put_u64(z.len() as u64);
            c.out.extend(z);
        });
        section(&mut self, "STRINGS", &|c| {
            let s = c.strings.clone();
            c.put_index_list(&s);
        });
        section(&mut self, "FIELDS", &|c| {
            c.put_u64(c.fields.len() as u64);
            let t: Vec<i32> = c.fields.iter().map(|f| f.0 as i32).collect();
            let z = compress_ints(&t);
            c.put_u64(z.len() as u64);
            c.out.extend(z);
            let reps: Vec<u8> = c.fields.iter().flat_map(|f| f.1.to_le_bytes()).collect();
            let z = fast_compress(&reps);
            c.put_u64(z.len() as u64);
            c.out.extend(z);
        });
        section(&mut self, "FIELDSETS", &|c| {
            let s: Vec<i32> = c.field_sets.iter().map(|&x| x as i32).collect();
            c.put_u64(s.len() as u64);
            let z = compress_ints(&s);
            c.put_u64(z.len() as u64);
            c.out.extend(z);
        });
        section(&mut self, "PATHS", &|c| {
            c.put_u64(c.paths.len() as u64);
            c.put_u64(pix.len() as u64);
            for list in [&pix, &pel, &pjump] {
                let z = compress_ints(list);
                c.put_u64(z.len() as u64);
                c.out.extend(z);
            }
        });
        section(&mut self, "SPECS", &|c| {
            c.put_u64(c.specs.len() as u64);
            for k in 0..3 {
                let list: Vec<i32> = c.specs.iter().map(|s| [s.0, s.1, s.2][k] as i32).collect();
                let z = compress_ints(&list);
                c.put_u64(z.len() as u64);
                c.out.extend(z);
            }
        });
        let at = self.out.len() as u64;
        self.put_u64(toc.len() as u64);
        for (name, start, size) in &toc {
            let mut n = [0u8; 16];
            n[..name.len()].copy_from_slice(name.as_bytes());
            self.out.extend(n);
            self.put_u64(*start);
            self.put_u64(*size);
        }
        self.out[..8].copy_from_slice(b"PXR-USDC");
        self.out[8..11].copy_from_slice(&[0, 8, 0]);
        self.out[16..24].copy_from_slice(&at.to_le_bytes());
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reverse of [`compress_ints`], as OpenUSD reads them.
    fn decode(z: &[u8], n: usize) -> Vec<i32> {
        assert_eq!(z[0], 0);
        // (one literal run)
        let mut p = 2;
        let mut len = (z[1] >> 4) as usize;
        if len == 15 {
            loop {
                let b = z[p] as usize;
                p += 1;
                len += b;
                if b != 255 {
                    break;
                }
            }
        }
        let raw = &z[p..p + len];
        assert_eq!(p + len, z.len());
        let common = i32::from_le_bytes(raw[0..4].try_into().unwrap());
        let codes = &raw[4..4 + (2 * n).div_ceil(8)];
        let mut q = 4 + codes.len();
        let mut prev = 0i32;
        (0..n)
            .map(|i| {
                let d = match (codes[i / 4] >> (2 * (i % 4))) & 3 {
                    0 => common,
                    1 => {
                        q += 1;
                        raw[q - 1] as i8 as i32
                    }
                    2 => {
                        q += 2;
                        i16::from_le_bytes(raw[q - 2..q].try_into().unwrap()) as i32
                    }
                    _ => {
                        q += 4;
                        i32::from_le_bytes(raw[q - 4..q].try_into().unwrap())
                    }
                };
                prev = prev.wrapping_add(d);
                prev
            })
            .collect()
    }

    #[test]
    fn integers_code_and_decode() {
        let v: Vec<i32> = vec![123, 124, 125, 100125, 100125, 100126, 100126, -5, i32::MAX, i32::MIN, 0, 1, 2, 3, 4, 5, 6, 7, 300];
        assert_eq!(decode(&compress_ints(&v), v.len()), v);
        let long: Vec<i32> = (0..5000).map(|i| (i * 7919) % 1000).collect();
        assert_eq!(decode(&compress_ints(&long), long.len()), long);
    }

    #[test]
    fn paths_form_a_tree() {
        let mut c = Crate::new();
        c.spec("/", Spec::PseudoRoot, &[("primChildren", Val::Tokens(vec!["A"]))]);
        c.spec("/A", Spec::Prim, &[("specifier", Val::SpecifierDef)]);
        c.spec("/A/B", Spec::Prim, &[("specifier", Val::SpecifierDef)]);
        c.spec("/A.x", Spec::Attribute, &[("typeName", Val::Token("float"))]);
        c.spec("/A/B.y", Spec::Attribute, &[("connectionPaths", Val::Paths(vec!["/A.x"]))]);
        let (ix, el, jump) = c.path_tree();
        let names: Vec<&str> = ix.iter().map(|&i| c.paths[i as usize].as_str()).collect();
        assert_eq!(names, ["/", "/A", "/A/B", "/A/B.y", "/A.x"]);
        assert!(el[3] < 0 && el[4] < 0 && el[1] > 0);
        // "/" has a child only, "/A" a child only, "/A/B" a child and a
        // sibling two on, "/A/B.y" and "/A.x" neither
        assert_eq!(jump, [-1, -1, 2, -2, -2]);
        let f = c.finish();
        assert_eq!(&f[..8], b"PXR-USDC");
    }
}
