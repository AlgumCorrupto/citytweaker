//! PS2 paletted textures (PSMT8 / PSMT4), ported from mc3_extract_textures.py.
use crate::data::{Pck, ALLOC_HDR, BASE, HDR};
use crate::pcsx2;
use std::collections::HashMap;

const BLOCK32: [usize; 32] = [0,1,4,5,16,17,20,21,2,3,6,7,18,19,22,23,8,9,12,13,24,25,28,29,10,11,14,15,26,27,30,31];
const COLUMNWORD32: [usize; 16] = [0,1,4,5,8,9,12,13,2,3,6,7,10,11,14,15];
const BLOCK4: [usize; 32] = [0,2,8,10,1,3,9,11,4,6,12,14,5,7,13,15,16,18,24,26,17,19,25,27,20,22,28,30,21,23,29,31];

const COLUMNWORD4: [usize; 256] = [
    0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,
    2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,
    8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,
    10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,
    8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,
    10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,
    0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,0,1,4,5,8,9,12,13,
    2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,2,3,6,7,10,11,14,15,
];
const COLUMNBYTE4: [usize; 128] = [
    0,0,0,0,0,0,0,0,2,2,2,2,2,2,2,2,4,4,4,4,4,4,4,4,6,6,6,6,6,6,6,6,
    0,0,0,0,0,0,0,0,2,2,2,2,2,2,2,2,4,4,4,4,4,4,4,4,6,6,6,6,6,6,6,6,
    1,1,1,1,1,1,1,1,3,3,3,3,3,3,3,3,5,5,5,5,5,5,5,5,7,7,7,7,7,7,7,7,
    1,1,1,1,1,1,1,1,3,3,3,3,3,3,3,3,5,5,5,5,5,5,5,5,7,7,7,7,7,7,7,7,
];

fn unswizzle8(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0; w * h];
    for y in 0..h {
        for x in 0..w {
            let block = (y & !0xf) * w + (x & !0xf) * 2;
            let swap = (((y + 2) >> 2) & 1) * 4;
            let py = (((y & !3) >> 1) + (y & 1)) & 7;
            let column = py * w * 2 + ((x + swap) & 7) * 4;
            let byte = ((y >> 1) & 1) + ((x >> 2) & 2);
            out[y * w + x] = src[(block + column + byte).min(src.len() - 1)];
        }
    }
    out
}

fn gs_word32(x: usize, y: usize, dbw: usize) -> usize {
    let page_y = y >> 5;
    let in_y = y - 32 * page_y;
    let page_x = x >> 6;
    let in_x = x - (page_x << 6);
    let row = 8 * (in_y >> 3);
    16 * ((in_y - row) >> 1)
        + (BLOCK32[(in_x >> 3) + row] << 6)
        + ((page_x + page_y * dbw) << 11)
        + COLUMNWORD32[8 * ((in_y - row) & 1) + in_x - 8 * (in_x >> 3)]
}

fn unswizzle4(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let dbw4 = ((w + 63) >> 6).max(1);
    let (ow, oh) = if w == h { (h >> 1, h >> 2) } else { (w >> 2, h >> 1) };
    let (ow, oh) = (ow.max(1), oh.max(1));
    let dbw32 = ((ow + 63) >> 6).max(1);
    let mut rev = HashMap::new();
    for y in 0..oh {
        for x in 0..ow {
            rev.insert(gs_word32(x, y, dbw32), y * ow + x);
        }
    }
    let mut out = vec![0; w * h];
    for y in 0..h {
        let page_y = (y >> 7) * (dbw4 >> 1);
        let in_y = y - ((y >> 7) << 7);
        let block_y = in_y >> 4;
        let sub_y = in_y - 16 * block_y;
        let col_y = sub_y >> 2;
        for x in 0..w {
            let page_x = x >> 7;
            let in_x = x - (page_x << 7);
            let block_x = in_x >> 5;
            let i = in_x - 32 * block_x + 32 * (sub_y - 4 * col_y);
            let word = 16 * col_y
                + (BLOCK4[4 * block_y + block_x] << 6)
                + ((page_x + page_y) << 11)
                + COLUMNWORD4[128 * (col_y & 1) + i];
            let nibble = COLUMNBYTE4[i];
            let gs_byte = 4 * word + (nibble >> 1);
            if let Some(&n) = rev.get(&(gs_byte >> 2)) {
                if let Some(&b) = src.get(4 * n + (gs_byte & 3)) {
                    out[y * w + x] = if nibble & 1 == 1 { b >> 4 } else { b & 0xf };
                }
            }
        }
    }
    out
}

#[derive(Clone, Copy)]
pub struct Desc {
    psm: u32,
    w: usize,
    h: usize,
    swizzled: bool,
}

/// A TEX0 descriptor at `off`, if the bytes there really are one.
pub fn descriptor(p: Pck, off: usize) -> Option<Desc> {
    if off < 8 || off + 8 > p.len() {
        return None;
    }
    let (lo, hi) = (p.u32(off), p.u32(off + 4));
    let psm = (lo >> 20) & 0x3f;
    let (tbw, tw) = ((lo >> 14) & 0x3f, (lo >> 26) & 0xf);
    let th = ((lo >> 30) & 3) | ((hi & 3) << 2);
    if !(psm == 19 || psm == 20) || tbw == 0 || tbw > 16 || !(3..=10).contains(&tw) || !(3..=10).contains(&th) {
        return None;
    }
    let (w, h) = (1usize << tw, 1usize << th);
    if tbw as usize != (w / 64).max(1) {
        return None;
    }
    let q = p.u32(off - 8);
    let (aw, ah) = (q & 0x1f, (q >> 5) & 0x1f);
    let (ow, oh) = if psm == 19 { (w / 2, h / 2) } else if w == h { (h / 2, h / 4) } else { (w / 4, h / 2) };
    let log = |v: usize| v.max(1).ilog2();
    let swizzled = aw == log(ow) && ah == log(oh);
    if !swizzled && !(aw == log(w) && ah == log(h)) {
        return None;
    }
    Some(Desc { psm, w, h, swizzled })
}

/// Offsets that start a mip chain (descriptors 16 bytes apart).
pub fn chain_starts(p: Pck) -> std::collections::HashSet<usize> {
    let mut starts = std::collections::HashSet::new();
    let mut last = 0;
    for off in (8..p.len().saturating_sub(8)).step_by(4) {
        if descriptor(p, off).is_some() {
            if off - last != 16 {
                starts.insert(off);
            }
            last = off;
        }
    }
    starts
}

/// How many .ppf pages the textures of a .pck refer to (the highest page number + 1).
pub fn pages_needed(p: Pck) -> usize {
    chain_starts(p)
        .into_iter()
        .filter_map(|tex0| {
            let obj = tex0.checked_sub(16)?;
            let reference = p.u32(obj + 72 + 8);
            (p.u8(obj + 4) == 0 && reference >> 23 != 0).then(|| (reference & 0x7f_ffff) as usize + 1)
        })
        .max()
        .unwrap_or(0)
}

/// The game keeps a 16x16 stand-in of each texture, with its own palette, in a bank inside the
/// .pck and draws it in the distance. PCSX2 sees it as a separate texture, so a replacement
/// needs its name too.
///
/// Bank (pointer at 0x2a8): u16 count, u16, pointer to 4-bit pixels (128 bytes each), pointer
/// to palettes (64 bytes each). The texture record holds the tile number + 1 at +136, bit 21.
fn tile_name(p: Pck, tex0: usize) -> Option<String> {
    let tile = ((p.u32(tex0 + 120) >> 21) & 0x3ff) as usize;
    let bank = p.ptr(0x2a8)?;
    if tile == 0 || tile > p.u16(bank) as usize {
        return None;
    }
    let pixels = p.ptr(bank + 4)? + (tile - 1) * 128;
    let palette = p.ptr(bank + 8)? + (tile - 1) * 64;
    let indices = p.0.get(pixels..pixels + 128)?.iter().flat_map(|&b| [b & 15, b >> 4]).collect();
    let level = pcsx2::Level { w: 16, h: 16, four_bit: true, indices };
    pcsx2::names(&[level], p.0.get(palette..palette + 64)?).pop()
}

/// Page start offsets of a .ppf file.
pub fn load_pages(ppf: &[u8]) -> Vec<usize> {
    let p = Pck(ppf);
    if !ppf.starts_with(b"pf05") {
        return Vec::new();
    }
    (0..(p.u32(4) as usize).min(ppf.len() / 4))
        .map(|i| (p.u32(12 + i * 4) & 0x7ffff) as usize * 2048)
        .collect()
}

#[derive(Clone)]
pub struct Texture {
    pub label: String,
    pub w: usize,
    pub h: usize,
    /// RGBA, upright (first row is the top).
    pub rgba: Vec<u8>,
    /// PCSX2 file names, from the original data (kept when the texture is replaced).
    pub pcsx2: Vec<String>,
    /// Full resolution replacement, for the PCSX2 export.
    pub hires: Option<image::RgbaImage>,
    /// Replacement file in the PCSX2 folder this was loaded from.
    pub source: Option<std::path::PathBuf>,
}

/// Decodes the base level of the texture whose first TEX0 is at `tex0`.
pub fn decode(p: Pck, tex0: usize, ppf: &[u8], pages: &[usize]) -> Option<Texture> {
    let obj = tex0.checked_sub(16)?;
    if p.u8(obj + 4) != 0 {
        return None;
    }
    let mut levels: Vec<(Desc, &[u8], usize, String)> = Vec::new();
    let mut off = tex0;
    while let Some(d) = descriptor(p, off) {
        let k = levels.len();
        let entry = obj + 72 + 12 * k;
        let (ptr, in_page, reference) = (p.u32(entry), p.u32(entry + 4) as usize, p.u32(entry + 8));
        let level = if reference >> 23 != 0 {
            let page = (reference & 0x7f_ffff) as usize;
            match pages.get(page) {
                Some(&base) if in_page <= 0x11000 => {
                    Some((d, ppf, base + in_page + ALLOC_HDR, format!("page {page} +{in_page:#x}")))
                }
                _ => None,
            }
        } else if (BASE..BASE + 0x200_0000).contains(&ptr) {
            let a = (ptr - BASE) as usize + HDR + ALLOC_HDR;
            Some((d, p.0, a, format!("pck {a:#x}")))
        } else {
            None
        };
        let Some(level) = level else { break };
        levels.push(level);
        off += 16;
    }
    let (first, _, _, place) = levels.first()?.clone();
    let (last, pal_src, last_at, _) = levels.last()?.clone();
    let size = |d: Desc| if d.psm == 19 { d.w * d.h } else { d.w * d.h / 2 };

    let entries = if last.psm == 19 { 256 } else { 16 };
    let after = last_at + size(last);
    let pal_bytes = [after, after + ALLOC_HDR].into_iter().find_map(|a| {
        let s = pal_src.get(a..a + entries * 4)?;
        s.chunks(4).all(|c| c[3] <= 0x80).then_some(s)
    });
    let mut palette: Vec<[u8; 4]> = match pal_bytes {
        Some(s) => s.chunks(4).map(|c| [c[0], c[1], c[2], (c[3] as u16 * 2).min(255) as u8]).collect(),
        None => (0..entries).map(|i| { let v = (i * 255 / (entries - 1)) as u8; [v, v, v, 255] }).collect(),
    };
    // Palette in index order with untouched PS2 alpha, as PCSX2 hashes it.
    let mut raw_palette: Vec<u8> = pal_bytes.map(|s| s.to_vec()).unwrap_or_default();
    if entries == 256 && raw_palette.len() == 1024 {
        let stored = raw_palette.clone();
        for (i, c) in stored.chunks(4).enumerate() {
            let j = (i & !0x18) | ((i >> 1) & 8) | ((i << 1) & 0x10);
            raw_palette[j * 4..j * 4 + 4].copy_from_slice(c);
        }
    }
    if entries == 256 && pal_bytes.is_some() {
        let src_pal = palette.clone();
        for (i, c) in src_pal.iter().enumerate() {
            palette[(i & !0x18) | ((i >> 1) & 8) | ((i << 1) & 0x10)] = *c;
        }
    }
    if palette.iter().all(|c| c[3] == 0) {
        palette.iter_mut().for_each(|c| c[3] = 255);
    }

    let mut mips = Vec::new();
    for level in &levels {
        let (d, source, at) = (level.0, level.1, level.2);
        let Some(chunk) = source.get(at..at + size(d)) else { break };
        let indices: Vec<u8> = match (d.swizzled, d.psm) {
            (true, 19) => unswizzle8(chunk, d.w, d.h),
            (true, _) => unswizzle4(chunk, d.w, d.h),
            (false, 19) => chunk.to_vec(),
            (false, _) => chunk.iter().flat_map(|b| [b & 0xf, b >> 4]).collect(),
        };
        mips.push(pcsx2::Level { w: d.w, h: d.h, four_bit: d.psm != 19, indices });
    }
    let mut names = if raw_palette.is_empty() { Vec::new() } else { pcsx2::names(&mips, &raw_palette) };
    names.extend(tile_name(p, tex0));
    let (w, h) = (first.w, first.h);
    let indices = &mips.first()?.indices;
    // Stored bottom-up.
    let rgba = indices
        .chunks(w)
        .rev()
        .flatten()
        .flat_map(|&i| palette.get(i as usize).copied().unwrap_or([255, 0, 255, 255]))
        .collect();
    Some(Texture { label: format!("{place} ({w}x{h})"), w, h, rgba, pcsx2: names, hires: None, source: None })
}
