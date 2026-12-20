//! Minimal dependency-free PNG writer (RGB8 and Gray16).
//!
//! Deflate is implemented with a hash-chain LZ77 matcher and Huffman codes
//! chosen per block (dynamic, fixed or stored), which gives reasonable file
//! sizes for rendered images without pulling in external crates.

use std::io::Write;

fn crc32_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (n, e) in t.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        *e = c;
    }
    t
}

fn crc32(table: &[u32; 256], data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Bit writer for deflate (LSB first).
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, len: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += len;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

const LEN_BASE: [u32; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u32; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// symbols per deflate block (bounds the memory of the symbol buffer)
const BLOCK_SYMS: usize = 1 << 17;

/// distance symbol (0..=29) of a distance 1..=32768
fn dist_sym(d: u32) -> usize {
    let x = d - 1;
    if x < 4 {
        return x as usize;
    }
    let n = 31 - x.leading_zeros();
    (2 * n + ((x >> (n - 1)) & 1)) as usize
}

/// Code lengths (at most `limit` bits) of a Huffman code for `freq`: build the
/// tree, then repair a too deep tree by lengthening the cheapest short codes
/// and shortening again where the Kraft sum has room. One used symbol gets
/// length 1; unused symbols get 0.
fn code_lengths(freq: &[u32], limit: u32) -> Vec<u8> {
    let used: Vec<usize> = (0..freq.len()).filter(|&s| freq[s] > 0).collect();
    let mut lens = vec![0u8; freq.len()];
    if used.is_empty() {
        return lens;
    }
    if used.len() == 1 {
        lens[used[0]] = 1;
        return lens;
    }
    let n = used.len();
    let mut heap = std::collections::BinaryHeap::new();
    for (k, &s) in used.iter().enumerate() {
        heap.push(std::cmp::Reverse((freq[s] as u64, k)));
    }
    let mut parent = vec![0usize; 2 * n - 1];
    let mut next = n;
    while heap.len() > 1 {
        let std::cmp::Reverse((fa, a)) = heap.pop().unwrap();
        let std::cmp::Reverse((fb, b)) = heap.pop().unwrap();
        parent[a] = next;
        parent[b] = next;
        heap.push(std::cmp::Reverse((fa + fb, next)));
        next += 1;
    }
    let mut depth = vec![0u32; 2 * n - 1];
    for k in (0..2 * n - 2).rev() {
        depth[k] = depth[parent[k]] + 1;
    }
    let mut l: Vec<u32> = (0..n).map(|k| depth[k].min(limit)).collect();
    let cap = 1u64 << limit;
    let mut kraft: u64 = l.iter().map(|&x| 1u64 << (limit - x)).sum();
    while kraft > cap {
        let mut best = usize::MAX;
        for k in 0..n {
            if l[k] < limit && (best == usize::MAX || l[k] > l[best] || (l[k] == l[best] && freq[used[k]] < freq[used[best]])) {
                best = k;
            }
        }
        l[best] += 1;
        kraft -= 1u64 << (limit - l[best]);
    }
    if kraft < cap {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| freq[used[b]].cmp(&freq[used[a]]).then(a.cmp(&b)));
        loop {
            let mut changed = false;
            for &k in &order {
                if l[k] > 1 && kraft + (1u64 << (limit - l[k])) <= cap {
                    kraft += 1u64 << (limit - l[k]);
                    l[k] -= 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    for (k, &s) in used.iter().enumerate() {
        lens[s] = l[k] as u8;
    }
    lens
}

/// Canonical codes of code lengths, already bit reversed for the LSB first writer.
fn canon_codes(lens: &[u8]) -> Vec<u16> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for b in 1..16 {
        code = (code + count[b - 1]) << 1;
        next[b] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            (c.reverse_bits() >> (32 - l as u32)) as u16
        })
        .collect()
}

fn fixed_litlen_lens() -> Vec<u8> {
    (0..288).map(|s| match s { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect()
}

/// Run-length tokens (symbol, extra bits value) of a code length sequence.
fn rle_lengths(seq: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < seq.len() {
        let v = seq[i];
        let mut run = 1;
        while i + run < seq.len() && seq[i + run] == v {
            run += 1;
        }
        i += run;
        if v == 0 {
            while run >= 11 {
                let r = run.min(138);
                out.push((18, (r - 11) as u8));
                run -= r;
            }
            if run >= 3 {
                out.push((17, (run - 3) as u8));
                run = 0;
            }
        } else {
            out.push((v, 0));
            run -= 1;
            while run >= 3 {
                let r = run.min(6);
                out.push((16, (r - 3) as u8));
                run -= r;
            }
        }
        for _ in 0..run {
            out.push((v, 0));
        }
    }
    out
}

const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Write one deflate block of LZ77 symbols (literal: `lit`, match: `dist << 9 | len`)
/// covering `data[start..end]`, as the smallest of stored, fixed and dynamic.
fn flush_block(b: &mut Bits, syms: &[u32], data: &[u8], start: usize, end: usize, last: bool, len_sym: &[u8; 259]) {
    let mut lf = vec![0u32; 286];
    let mut df = vec![0u32; 30];
    let mut extra_bits = 0u64;
    for &s in syms {
        let d = s >> 9;
        if d == 0 {
            lf[(s & 511) as usize] += 1;
        } else {
            let len = s & 511;
            let ls = len_sym[len as usize] as usize;
            let ds = dist_sym(d);
            lf[257 + ls] += 1;
            df[ds] += 1;
            extra_bits += (LEN_EXTRA[ls] + DIST_EXTRA[ds]) as u64;
        }
    }
    lf[256] += 1;
    let mut llens = code_lengths(&lf, 15);
    let mut dlens = code_lengths(&df, 15);
    if dlens.iter().all(|&l| l == 0) {
        dlens[0] = 1;
    }
    let hlit = (llens.iter().rposition(|&l| l > 0).unwrap() + 1).max(257);
    let hdist = (dlens.iter().rposition(|&l| l > 0).unwrap() + 1).max(1);
    let mut seq: Vec<u8> = llens[..hlit].to_vec();
    seq.extend_from_slice(&dlens[..hdist]);
    let toks = rle_lengths(&seq);
    let mut cf = vec![0u32; 19];
    let mut tok_bits = 0u64;
    for &(t, _) in &toks {
        cf[t as usize] += 1;
        tok_bits += match t { 16 => 2, 17 => 3, 18 => 7, _ => 0 };
    }
    let clens = code_lengths(&cf, 7);
    let hclen = (CL_ORDER.iter().rposition(|&s| clens[s] > 0).unwrap() + 1).max(4);
    let mut dyn_bits = 3 + 5 + 5 + 4 + 3 * hclen as u64 + tok_bits + extra_bits;
    for t in 0..19 {
        dyn_bits += cf[t] as u64 * clens[t] as u64;
    }
    for s in 0..286 {
        dyn_bits += lf[s] as u64 * llens[s] as u64;
    }
    for s in 0..30 {
        dyn_bits += df[s] as u64 * dlens[s] as u64;
    }
    let flens = fixed_litlen_lens();
    let mut fixed_bits = 3 + extra_bits;
    for s in 0..286 {
        fixed_bits += lf[s] as u64 * flens[s] as u64;
    }
    for s in 0..30 {
        fixed_bits += df[s] as u64 * 5;
    }
    let span = end - start;
    let stored_bits = span as u64 * 8 + ((span + 65534) / 65535).max(1) as u64 * 40;
    if stored_bits < dyn_bits.min(fixed_bits) {
        let mut pos = start;
        loop {
            let n = (end - pos).min(65535);
            let fin = last && pos + n == end;
            b.put(fin as u32, 1);
            b.put(0, 2);
            if b.n > 0 {
                b.put(0, 8 - b.n);
            }
            b.out.extend_from_slice(&(n as u16).to_le_bytes());
            b.out.extend_from_slice(&(!(n as u16)).to_le_bytes());
            b.out.extend_from_slice(&data[pos..pos + n]);
            pos += n;
            if pos >= end {
                break;
            }
        }
        return;
    }
    b.put(last as u32, 1);
    let (lcodes, dcodes);
    if dyn_bits < fixed_bits {
        b.put(2, 2);
        b.put((hlit - 257) as u32, 5);
        b.put((hdist - 1) as u32, 5);
        b.put((hclen - 4) as u32, 4);
        for &s in &CL_ORDER[..hclen] {
            b.put(clens[s] as u32, 3);
        }
        let ccodes = canon_codes(&clens);
        for &(t, e) in &toks {
            b.put(ccodes[t as usize] as u32, clens[t as usize] as u32);
            match t {
                16 => b.put(e as u32, 2),
                17 => b.put(e as u32, 3),
                18 => b.put(e as u32, 7),
                _ => {}
            }
        }
        lcodes = canon_codes(&llens);
        dcodes = canon_codes(&dlens);
    } else {
        b.put(1, 2);
        llens = flens;
        dlens = vec![5u8; 30];
        lcodes = canon_codes(&llens);
        dcodes = canon_codes(&dlens);
    }
    for &s in syms {
        let d = s >> 9;
        if d == 0 {
            let l = (s & 511) as usize;
            b.put(lcodes[l] as u32, llens[l] as u32);
        } else {
            let len = s & 511;
            let ls = len_sym[len as usize] as usize;
            b.put(lcodes[257 + ls] as u32, llens[257 + ls] as u32);
            b.put(len - LEN_BASE[ls], LEN_EXTRA[ls]);
            let ds = dist_sym(d);
            b.put(dcodes[ds] as u32, dlens[ds] as u32);
            b.put(d - DIST_BASE[ds], DIST_EXTRA[ds]);
        }
    }
    b.put(lcodes[256] as u32, llens[256] as u32);
}

/// Deflate: hash-chain LZ77 matcher, then blocks of Huffman coded symbols
/// (dynamic, fixed or stored, whichever is smallest per block).
fn deflate(data: &[u8]) -> Vec<u8> {
    const WIN: usize = 32768;
    const HBITS: usize = 15;
    let mut len_sym = [0u8; 259];
    for (l, e) in len_sym.iter_mut().enumerate().skip(3) {
        *e = LEN_BASE.iter().rposition(|&x| x as usize <= l).unwrap() as u8;
    }
    let mut head = vec![usize::MAX; 1 << HBITS];
    // (a ring of the last WIN positions, each holding the distance to the
    // previous position of its hash, more than WIN meaning none in reach: the
    // walk below only reads the slot of a candidate at most WIN back, which
    // no later position has overwritten; a fixed length lets the masked
    // index go without a bounds check)
    let mut prev: Box<[u32; WIN]> = vec![u32::MAX; WIN].into_boxed_slice().try_into().unwrap();
    let link = |pos: usize, before: usize| -> u32 { if before == usize::MAX { u32::MAX } else { (pos - before).min(WIN + 1) as u32 } };
    let hash = |i: usize| -> usize {
        let v = (data[i] as u32) | (data[i + 1] as u32) << 8 | (data[i + 2] as u32) << 16;
        (v.wrapping_mul(0x9E3779B1) >> (32 - HBITS)) as usize
    };
    let mut b = Bits { out: Vec::with_capacity(data.len() / 2), acc: 0, n: 0 };
    let mut syms: Vec<u32> = Vec::with_capacity(BLOCK_SYMS);
    let mut bstart = 0;
    let mut i = 0;
    while i < data.len() {
        if syms.len() >= BLOCK_SYMS {
            flush_block(&mut b, &syms, data, bstart, i, false, &len_sym);
            syms.clear();
            bstart = i;
        }
        let mut best_len = 0;
        let mut best_dist = 0;
        if i + 3 <= data.len() {
            let h = hash(i);
            let mut cand = head[h];
            let mut chain = 0;
            while cand != usize::MAX && i - cand <= WIN && chain < 32 {
                let max = (data.len() - i).min(258);
                let mut l = 0;
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max {
                        break;
                    }
                }
                let d = prev[cand & (WIN - 1)] as usize;
                cand = if d > WIN { usize::MAX } else { cand - d };
                chain += 1;
            }
            prev[i & (WIN - 1)] = link(i, head[h]);
            head[h] = i;
        }
        if best_len >= 3 {
            syms.push((best_dist as u32) << 9 | best_len as u32);
            for k in i + 1..i + best_len {
                if k + 3 <= data.len() {
                    let h = hash(k);
                    prev[k & (WIN - 1)] = link(k, head[h]);
                    head[h] = k;
                }
            }
            i += best_len;
        } else {
            syms.push(data[i] as u32);
            i += 1;
        }
    }
    flush_block(&mut b, &syms, data, bstart, data.len(), true, &len_sym);
    b.finish()
}

/// A zlib stream (also the ZIP compression of OpenEXR pictures).
pub(crate) fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend(deflate(data));
    out.extend(adler32(data).to_be_bytes());
    out
}

fn chunk(out: &mut Vec<u8>, table: &[u32; 256], kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut c = Vec::with_capacity(4 + data.len());
    c.extend_from_slice(kind);
    c.extend_from_slice(data);
    out.extend(&c);
    out.extend(crc32(table, &c).to_be_bytes());
}

/// Encode a PNG. `bytes_per_pixel` = 3 (RGB8) or 2 (Gray16 big endian).
fn encode(width: usize, height: usize, pixels: &[u8], color_type: u8, bit_depth: u8, bpp: usize) -> Vec<u8> {
    let table = crc32_table();
    let mut raw = Vec::with_capacity((width * bpp + 1) * height);
    // filter: Sub for each row (works well for smooth renders)
    for y in 0..height {
        let row = &pixels[y * width * bpp..(y + 1) * width * bpp];
        raw.push(1);
        for (i, &v) in row.iter().enumerate() {
            let left = if i >= bpp { row[i - bpp] } else { 0 };
            raw.push(v.wrapping_sub(left));
        }
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend((width as u32).to_be_bytes());
    ihdr.extend((height as u32).to_be_bytes());
    ihdr.extend([bit_depth, color_type, 0, 0, 0]);
    chunk(&mut out, &table, b"IHDR", &ihdr);
    chunk(&mut out, &table, b"IDAT", &zlib(&raw));
    chunk(&mut out, &table, b"IEND", &[]);
    out
}

/// PNG file contents of a 1 bit greyscale image (`Save1bitPNG`): `on`
/// pixels are white.
pub fn encode_gray1(width: usize, height: usize, on: &[bool]) -> Vec<u8> {
    let table = crc32_table();
    let rb = width.div_ceil(8);
    let mut raw = Vec::with_capacity((rb + 1) * height);
    for y in 0..height {
        raw.push(0);
        for b in 0..rb {
            let mut byte = 0u8;
            for k in 0..8 {
                let x = b * 8 + k;
                if x < width && on[y * width + x] {
                    byte |= 0x80 >> k;
                }
            }
            raw.push(byte);
        }
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend((width as u32).to_be_bytes());
    ihdr.extend((height as u32).to_be_bytes());
    ihdr.extend([1, 0, 0, 0, 0]);
    chunk(&mut out, &table, b"IHDR", &ihdr);
    chunk(&mut out, &table, b"IDAT", &zlib(&raw));
    chunk(&mut out, &table, b"IEND", &[]);
    out
}

/// PNG file contents of an 8 bit RGB image.
pub fn encode_rgb(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    encode(width, height, rgb, 2, 8, 3)
}

pub fn write_rgb(path: &str, width: usize, height: usize, rgb: &[u8]) -> std::io::Result<()> {
    let data = encode(width, height, rgb, 2, 8, 3);
    std::fs::File::create(path)?.write_all(&data)
}

/// `png` (from the encoders here) with a tEXt chunk `key` = `text` before
/// its IEND chunk; the text is stored as Latin-1 (other characters as '?').
pub fn with_text(mut png: Vec<u8>, key: &str, text: &str) -> Vec<u8> {
    let latin1 = |s: &str| s.chars().map(|c| if (c as u32) < 256 && c != '\0' { c as u8 } else { b'?' }).collect::<Vec<u8>>();
    let mut data = latin1(key);
    data.push(0);
    data.extend(latin1(text));
    let iend = png.split_off(png.len() - 12);
    chunk(&mut png, &crc32_table(), b"tEXt", &data);
    png.extend(iend);
    png
}

/// `png` (from the encoders here) with a chunk of `kind` and `data` right
/// after its IHDR chunk, before the image data (where `eXIf` belongs).
pub fn with_chunk_before_idat(png: Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    // signature (8) + IHDR (4 + 4 + 13 + 4)
    let at = 8 + 25;
    if png.len() < at || &png[12..16] != b"IHDR" {
        return png;
    }
    let mut out = png[..at].to_vec();
    chunk(&mut out, &crc32_table(), kind, data);
    out.extend_from_slice(&png[at..]);
    out
}

/// PNG file contents of an 8 bit RGBA image (straight alpha).
pub fn encode_rgba(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    encode(width, height, rgba, 6, 8, 4)
}

/// PNG file contents of a 16 bit RGB image.
pub fn encode_rgb16(width: usize, height: usize, rgb: &[u16]) -> Vec<u8> {
    let bytes: Vec<u8> = rgb.iter().flat_map(|v| v.to_be_bytes()).collect();
    encode(width, height, &bytes, 2, 16, 6)
}

/// PNG file contents of an 8 bit greyscale image.
pub fn encode_gray8(width: usize, height: usize, gray: &[u8]) -> Vec<u8> {
    encode(width, height, gray, 0, 8, 1)
}

/// PNG file contents of a 16 bit greyscale image.
pub fn encode_gray16(width: usize, height: usize, gray: &[u16]) -> Vec<u8> {
    let bytes: Vec<u8> = gray.iter().flat_map(|v| v.to_be_bytes()).collect();
    encode(width, height, &bytes, 0, 16, 2)
}

pub fn write_gray16(path: &str, width: usize, height: usize, gray: &[u16]) -> std::io::Result<()> {
    std::fs::File::create(path)?.write_all(&encode_gray16(width, height, gray))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb16_reads_back() {
        let px: Vec<u16> = vec![0, 1, 65535, 300, 40000, 12345];
        let img = crate::image::decode(&encode_rgb16(2, 1, &px)).unwrap();
        assert!(img.deep);
        assert_eq!(img.data.iter().flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<u16>>(), px);
    }

    #[test]
    fn crc_known_value() {
        let t = crc32_table();
        assert_eq!(crc32(&t, b"IEND"), 0xAE426082);
    }

    #[test]
    fn text_chunk_before_iend() {
        let p = with_text(encode_rgb(1, 1, &[1, 2, 3]), "Comment", "Mandelbulb3Dv18{a}");
        let i = p.windows(4).position(|w| w == b"tEXt").unwrap();
        assert_eq!(&p[i + 4..i + 12], b"Comment\0");
        assert_eq!(u32::from_be_bytes(p[i - 4..i].try_into().unwrap()), 26);
        assert_eq!(&p[p.len() - 8..p.len() - 4], b"IEND");
    }

    #[test]
    fn adler_known_value() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E60398);
    }

    fn rt(data: &[u8]) -> usize {
        let z = zlib(data);
        assert_eq!(&z[..2], &[0x78, 0x01]);
        assert_eq!(u32::from_be_bytes(z[z.len() - 4..].try_into().unwrap()), adler32(data));
        let back = crate::image::inflate(&z[2..z.len() - 4]).unwrap();
        assert!(back == data, "round trip differs (len {})", data.len());
        z.len()
    }

    fn rng(seed: &mut u64) -> u8 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as u8
    }

    /// filtered gradient with noise, like a Sub filtered render
    fn picture_like(w: usize, h: usize) -> Vec<u8> {
        let mut seed = 7u64;
        let mut raw = Vec::new();
        for y in 0..h {
            raw.push(1);
            let mut prev = [0u8; 3];
            for x in 0..w {
                for c in 0..3 {
                    let v = ((x * (c + 2) / 9 + y * 3) as u8).wrapping_add(rng(&mut seed) & 3);
                    raw.push(v.wrapping_sub(prev[c]));
                    prev[c] = v;
                }
            }
        }
        raw
    }

    fn edge_inputs() -> Vec<(&'static str, Vec<u8>)> {
        let mut seed = 1u64;
        let mut v: Vec<(&'static str, Vec<u8>)> = vec![("empty", vec![]), ("one", vec![42]), ("two", vec![1, 2])];
        v.push(("zeros1m", vec![0u8; 1 << 20]));
        for (name, n) in [("rand10", 10usize), ("rand1k", 1000), ("rand70k", 70000), ("rand1m", 1 << 20)] {
            v.push((name, (0..n).map(|_| rng(&mut seed)).collect()));
        }
        // all matches at one distance (distance 1), no literals but the first
        v.push(("run", vec![9u8; 5000]));
        // literals only (no matches): 256 distinct bytes
        v.push(("nomatch", (0..=255u8).collect()));
        // period 3 pattern: a single distance symbol
        v.push(("period3", (0..30000).map(|i| (i % 3) as u8 * 80).collect()));
        // two used literals only
        v.push(("twolits", (0..200).map(|i| ((i * 7 + i / 5) % 2) as u8).collect()));
        v.push(("picture", picture_like(900, 700)));
        v
    }

    #[test]
    fn deflate_round_trips() {
        for (_, d) in edge_inputs() {
            rt(&d);
        }
    }

    #[test]
    fn deflate_several_blocks() {
        // literal heavy data: more than BLOCK_SYMS symbols, so several blocks
        let mut seed = 3u64;
        let d: Vec<u8> = (0..BLOCK_SYMS * 3 + 1234).map(|_| rng(&mut seed) & 0x0f).collect();
        let z = zlib(&d);
        rt(&d);
        assert!(z.len() < d.len() * 6 / 10, "dynamic codes expected: {} of {}", z.len(), d.len());
    }

    #[test]
    fn deflate_big_picture() {
        let raw = picture_like(1000, 700);
        assert!(raw.len() >= 2_000_000);
        let n = rt(&raw);
        assert!(n < raw.len() / 2);
    }

    #[test]
    fn code_lengths_limited_and_complete() {
        // fibonacci-like frequencies force a very deep tree
        let mut f = vec![0u32; 40];
        let (mut a, mut b) = (1u32, 1u32);
        for x in f.iter_mut().take(36) {
            *x = a;
            let c = a.saturating_add(b);
            a = b;
            b = c;
        }
        for limit in [7u32, 15] {
            let l = code_lengths(&f, limit);
            assert!(l.iter().all(|&x| x as u32 <= limit));
            let k: u64 = l.iter().filter(|&&x| x > 0).map(|&x| 1u64 << (limit - x as u32)).sum();
            assert_eq!(k, 1u64 << limit);
            assert!(l.iter().zip(&f).all(|(&x, &q)| (x > 0) == (q > 0)));
        }
    }

    /// writes streams for a cross check with python3's zlib (run by hand)
    #[test]
    #[ignore]
    fn write_streams_for_python() {
        let dir = std::env::var("PNG_STREAM_DIR").unwrap();
        for (name, d) in edge_inputs() {
            std::fs::write(format!("{dir}/{name}.raw"), &d).unwrap();
            std::fs::write(format!("{dir}/{name}.z"), zlib(&d)).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn ring_timing() {
        let raw = picture_like(3840, 2160);
        let t = std::time::Instant::now();
        let z = zlib(&raw);
        eprintln!("4k synthetic: {} -> {} bytes, {:?}", raw.len(), z.len(), t.elapsed());
        if let Ok(p) = std::env::var("PNG_RAW_FILE") {
            let raw = std::fs::read(p).unwrap();
            let t = std::time::Instant::now();
            let z = zlib(&raw);
            eprintln!("file: {} -> {} bytes, {:?}", raw.len(), z.len(), t.elapsed());
        }
    }
}
