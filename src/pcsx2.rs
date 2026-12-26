//! The names PCSX2 gives to texture dumps and replacements (GSTextureReplacements.cpp):
//! `<xxh3 of the GS memory>-<xxh3 of the palette>-<PSM/TW/TH bits>.png`.
//! Block layouts are PCSX2's GSTables.cpp.
use crate::texture::Texture;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::{xxh3_64, Xxh3};

const COLUMN_TABLE_8: [u16; 256] = [
    0, 4, 16, 20, 32, 36, 48, 52, 2, 6, 18, 22, 34, 38, 50, 54,
    8, 12, 24, 28, 40, 44, 56, 60, 10, 14, 26, 30, 42, 46, 58, 62,
    33, 37, 49, 53, 1, 5, 17, 21, 35, 39, 51, 55, 3, 7, 19, 23,
    41, 45, 57, 61, 9, 13, 25, 29, 43, 47, 59, 63, 11, 15, 27, 31,
    96, 100, 112, 116, 64, 68, 80, 84, 98, 102, 114, 118, 66, 70, 82, 86,
    104, 108, 120, 124, 72, 76, 88, 92, 106, 110, 122, 126, 74, 78, 90, 94,
    65, 69, 81, 85, 97, 101, 113, 117, 67, 71, 83, 87, 99, 103, 115, 119,
    73, 77, 89, 93, 105, 109, 121, 125, 75, 79, 91, 95, 107, 111, 123, 127,
    128, 132, 144, 148, 160, 164, 176, 180, 130, 134, 146, 150, 162, 166, 178, 182,
    136, 140, 152, 156, 168, 172, 184, 188, 138, 142, 154, 158, 170, 174, 186, 190,
    161, 165, 177, 181, 129, 133, 145, 149, 163, 167, 179, 183, 131, 135, 147, 151,
    169, 173, 185, 189, 137, 141, 153, 157, 171, 175, 187, 191, 139, 143, 155, 159,
    224, 228, 240, 244, 192, 196, 208, 212, 226, 230, 242, 246, 194, 198, 210, 214,
    232, 236, 248, 252, 200, 204, 216, 220, 234, 238, 250, 254, 202, 206, 218, 222,
    193, 197, 209, 213, 225, 229, 241, 245, 195, 199, 211, 215, 227, 231, 243, 247,
    201, 205, 217, 221, 233, 237, 249, 253, 203, 207, 219, 223, 235, 239, 251, 255,
];
const COLUMN_TABLE_4: [u16; 512] = [
    0, 8, 32, 40, 64, 72, 96, 104, 2, 10, 34, 42, 66, 74, 98, 106, 4, 12, 36, 44, 68, 76, 100, 108, 6, 14, 38, 46, 70, 78, 102, 110,
    16, 24, 48, 56, 80, 88, 112, 120, 18, 26, 50, 58, 82, 90, 114, 122, 20, 28, 52, 60, 84, 92, 116, 124, 22, 30, 54, 62, 86, 94, 118, 126,
    65, 73, 97, 105, 1, 9, 33, 41, 67, 75, 99, 107, 3, 11, 35, 43, 69, 77, 101, 109, 5, 13, 37, 45, 71, 79, 103, 111, 7, 15, 39, 47,
    81, 89, 113, 121, 17, 25, 49, 57, 83, 91, 115, 123, 19, 27, 51, 59, 85, 93, 117, 125, 21, 29, 53, 61, 87, 95, 119, 127, 23, 31, 55, 63,
    192, 200, 224, 232, 128, 136, 160, 168, 194, 202, 226, 234, 130, 138, 162, 170, 196, 204, 228, 236, 132, 140, 164, 172, 198, 206, 230, 238, 134, 142, 166, 174,
    208, 216, 240, 248, 144, 152, 176, 184, 210, 218, 242, 250, 146, 154, 178, 186, 212, 220, 244, 252, 148, 156, 180, 188, 214, 222, 246, 254, 150, 158, 182, 190,
    129, 137, 161, 169, 193, 201, 225, 233, 131, 139, 163, 171, 195, 203, 227, 235, 133, 141, 165, 173, 197, 205, 229, 237, 135, 143, 167, 175, 199, 207, 231, 239,
    145, 153, 177, 185, 209, 217, 241, 249, 147, 155, 179, 187, 211, 219, 243, 251, 149, 157, 181, 189, 213, 221, 245, 253, 151, 159, 183, 191, 215, 223, 247, 255,
    256, 264, 288, 296, 320, 328, 352, 360, 258, 266, 290, 298, 322, 330, 354, 362, 260, 268, 292, 300, 324, 332, 356, 364, 262, 270, 294, 302, 326, 334, 358, 366,
    272, 280, 304, 312, 336, 344, 368, 376, 274, 282, 306, 314, 338, 346, 370, 378, 276, 284, 308, 316, 340, 348, 372, 380, 278, 286, 310, 318, 342, 350, 374, 382,
    321, 329, 353, 361, 257, 265, 289, 297, 323, 331, 355, 363, 259, 267, 291, 299, 325, 333, 357, 365, 261, 269, 293, 301, 327, 335, 359, 367, 263, 271, 295, 303,
    337, 345, 369, 377, 273, 281, 305, 313, 339, 347, 371, 379, 275, 283, 307, 315, 341, 349, 373, 381, 277, 285, 309, 317, 343, 351, 375, 383, 279, 287, 311, 319,
    448, 456, 480, 488, 384, 392, 416, 424, 450, 458, 482, 490, 386, 394, 418, 426, 452, 460, 484, 492, 388, 396, 420, 428, 454, 462, 486, 494, 390, 398, 422, 430,
    464, 472, 496, 504, 400, 408, 432, 440, 466, 474, 498, 506, 402, 410, 434, 442, 468, 476, 500, 508, 404, 412, 436, 444, 470, 478, 502, 510, 406, 414, 438, 446,
    385, 393, 417, 425, 449, 457, 481, 489, 387, 395, 419, 427, 451, 459, 483, 491, 389, 397, 421, 429, 453, 461, 485, 493, 391, 399, 423, 431, 455, 463, 487, 495,
    401, 409, 433, 441, 465, 473, 497, 505, 403, 411, 435, 443, 467, 475, 499, 507, 405, 413, 437, 445, 469, 477, 501, 509, 407, 415, 439, 447, 471, 479, 503, 511,
];

/// One mip level as stored by the game: palette indices, in GS row order.
pub struct Level {
    pub w: usize,
    pub h: usize,
    pub four_bit: bool,
    pub indices: Vec<u8>,
}

/// The bytes PCSX2 hashes for one level.
fn gs_bytes(level: &Level) -> Vec<u8> {
    let Level { w, h, four_bit, ref indices } = *level;
    let (bw, bh) = if four_bit { (32, 16) } else { (16, 16) };
    // Smaller than a block: the plain indices are hashed.
    if w < bw || h < bh {
        return indices.clone();
    }
    let table: &[u16] = if four_bit { &COLUMN_TABLE_4 } else { &COLUMN_TABLE_8 };
    let block_bytes = 256;
    let mut out = Vec::with_capacity(w / bw * (h / bh) * block_bytes);
    for by in 0..h / bh {
        for bx in 0..w / bw {
            let mut block = [0u8; 256];
            for y in 0..bh {
                for x in 0..bw {
                    let index = indices[(by * bh + y) * w + bx * bw + x];
                    let at = table[y * bw + x] as usize;
                    if four_bit {
                        block[at / 2] |= (index & 0xf) << ((at & 1) * 4);
                    } else {
                        block[at] = index;
                    }
                }
            }
            out.extend_from_slice(&block);
        }
    }
    out
}

/// Every name the game can produce for a texture. With mipmapping PCSX2 hashes the
/// range of levels a draw uses, so each contiguous range gets its own name.
/// `palette` is RGBA in index order with PS2 alpha (0x80 = opaque).
pub fn names(levels: &[Level], palette: &[u8]) -> Vec<String> {
    let clut = xxh3_64(palette);
    let data: Vec<Vec<u8>> = levels.iter().map(gs_bytes).collect();
    let mut out = Vec::new();
    for (first, level) in levels.iter().enumerate() {
        let psm: u32 = if level.four_bit { 0x14 } else { 0x13 };
        let bits = psm | level.w.max(1).ilog2() << 6 | level.h.max(1).ilog2() << 10;
        let mut hash = Xxh3::new();
        for bytes in &data[first..] {
            hash.update(bytes);
            out.push(format!("{:x}-{:x}-{:08x}.png", hash.digest(), clut, bits));
        }
    }
    out
}

/// Writes the texture into a PCSX2 `replacements` folder under all of its names.
/// Longest side shown in the editor. The file on disk is left as it is.
const SHOWN: u32 = 1024;

/// PNG and DDS files below `dir` by name; PCSX2 reads subfolders too.
fn files(dir: &Path, depth: u32, png: &mut HashMap<String, PathBuf>, dds: &mut HashSet<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 6 {
                files(&path, depth + 1, png, dds);
            }
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if let Some(stem) = name.strip_suffix(".dds") {
            dds.insert(format!("{stem}.png"));
        } else if name.ends_with(".png") {
            png.insert(name, path);
        }
    }
}

/// Shows the replacements found in `dir` on the matching textures. Returns a note for the status line.
pub fn apply(dir: &Path, textures: &mut [Texture]) -> String {
    let (mut png, mut dds) = (HashMap::new(), HashSet::new());
    files(dir, 0, &mut png, &mut dds);
    let (mut applied, mut failed, mut skipped) = (0, 0, 0);
    for texture in textures {
        // The distant 16x16 stand-in (00001114) may be shared, so other names go first.
        let mut names: Vec<&String> = texture.pcsx2.iter().collect();
        names.sort_by_key(|n| n.ends_with("00001114.png"));
        let Some(path) = names.iter().find_map(|n| png.get(n.as_str())).cloned() else {
            skipped += usize::from(names.iter().any(|n| dds.contains(n.as_str())));
            continue;
        };
        let Ok(image) = image::open(&path) else {
            failed += 1;
            continue;
        };
        let mut image = image.into_rgba8();
        // Back from the game's row order and PS2 alpha, the reverse of `export`.
        image::imageops::flip_vertical_in_place(&mut image);
        for pixel in image.pixels_mut() {
            pixel.0[3] = (pixel.0[3] as u16 * 2).min(255) as u8;
        }
        let longest = image.width().max(image.height());
        if longest > SHOWN {
            let size = |side: u32| (side * SHOWN / longest).max(1);
            image = image::imageops::resize(&image, size(image.width()), size(image.height()), image::imageops::FilterType::Triangle);
        }
        (texture.w, texture.h) = (image.width() as usize, image.height() as usize);
        texture.rgba = image.into_raw();
        texture.label = format!("replacement {} ({}x{})", path.file_name().unwrap_or_default().to_string_lossy(), texture.w, texture.h);
        texture.hires = None;
        texture.source = Some(path);
        applied += 1;
    }
    let mut note = format!("{applied} textures from the replacements folder");
    if failed > 0 {
        note += &format!(", {failed} unreadable");
    }
    if skipped > 0 {
        note += &format!(", {skipped} skipped (DDS is not supported)");
    }
    note
}

pub fn export(dir: &Path, texture: &Texture) -> Result<usize, String> {
    if texture.pcsx2.is_empty() {
        return Err("this texture has no PCSX2 name (it did not come from the game files)".into());
    }
    let mut image = match &texture.hires {
        Some(image) => image.clone(),
        None => image::RgbaImage::from_raw(texture.w as u32, texture.h as u32, texture.rgba.clone()).ok_or("bad texture size")?,
    };
    // PCSX2 sees the game's row order (upside down here) and PS2 alpha.
    image::imageops::flip_vertical_in_place(&mut image);
    for pixel in image.pixels_mut() {
        pixel.0[3] = ((pixel.0[3] as u16 + 1) / 2) as u8;
    }
    for name in &texture.pcsx2 {
        let to = dir.join(name);
        match &texture.source {
            // Loaded from the folder: copy the file as it is, so its full resolution survives.
            Some(from) if *from == to => {}
            Some(from) => {
                std::fs::copy(from, to).map_err(|e| e.to_string())?;
            }
            None => image.save(to).map_err(|e| e.to_string())?,
        }
    }
    Ok(texture.pcsx2.len())
}
