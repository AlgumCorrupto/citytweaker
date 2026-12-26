//! Angel Studios .tex files (assets/texture), paletted formats only.
//! Ported from tex_extract.py (Dummiesman/TexFileType, MIT).
use crate::texture::Texture;
use std::path::Path;

pub fn read(path: &Path) -> Result<Texture, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    parse(&data, path.file_stem().and_then(|s| s.to_str()).unwrap_or("tex"))
}

fn parse(data: &[u8], name: &str) -> Result<Texture, String> {
    let word = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let (Some(w), Some(h), Some(format)) = (word(0), word(2), word(4)) else {
        return Err("file too small".into());
    };
    let (w, h) = (w as usize, h as usize);
    // (palette entries, bits per pixel, palette alpha is meaningful)
    let (colours, bits, alpha) = match format {
        1 => (256, 8, false),  // P8
        14 => (256, 8, true),  // PA8
        15 => (16, 4, false),  // P4
        16 => (16, 4, true),   // PA4
        other => return Err(format!("unsupported .tex format {other}")),
    };
    // Header: five u16 and one i32, then a BGRA palette.
    const HEADER: usize = 14;
    let start = HEADER + colours * 4;
    let palette = data.get(HEADER..start).ok_or("truncated palette")?;
    let pixels = data.get(start..start + (w * h * bits + 7) / 8).ok_or("truncated image")?;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let index = if bits == 8 {
            pixels[i] as usize
        } else {
            // Low nibble is the first pixel.
            ((pixels[i / 2] >> ((i & 1) * 4)) & 0xf) as usize
        };
        let c = &palette[index * 4..index * 4 + 4];
        rgba.extend_from_slice(&[c[2], c[1], c[0], if alpha { c[3] } else { 255 }]);
    }
    Ok(Texture { label: format!("{name}.tex ({w}x{h})"), w, h, rgba, pcsx2: Vec::new(), hires: None, source: None })
}
