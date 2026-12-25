//! Minimal glTF 2.0 writer (.glb, or .gltf with an embedded buffer).
use crate::city::{Blend, Geom};
use crate::texture::Texture;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

#[derive(Default)]
struct Buffer {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buffer {
    fn view(&mut self, bytes: &[u8]) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], kind: &str) -> usize {
        let bytes: Vec<u8> = data.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes);
        let mut min = [f32::MAX; N];
        let mut max = [f32::MIN; N];
        for v in data {
            for i in 0..N {
                min[i] = min[i].min(v[i]);
                max[i] = max[i].max(v[i]);
            }
        }
        self.accessors.push(json!({"bufferView": view, "componentType": 5126, "count": data.len(), "type": kind,
            "min": min.to_vec(), "max": max.to_vec()}));
        self.accessors.len() - 1
    }

    fn indices(&mut self, data: &[u32]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|i| i.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": data.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }
}

fn png_bytes(t: &Texture, invert_alpha: bool, luminance_alpha: bool) -> Result<Vec<u8>, String> {
    let mut rgba = t.rgba.clone();
    for c in rgba.chunks_mut(4) {
        if invert_alpha {
            c[3] = 255 - c[3];
        }
        if luminance_alpha {
            c[3] = c[0].max(c[1]).max(c[2]);
        }
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, t.w as u32, t.h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn base64(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| (n << 8) | c.get(i).copied().unwrap_or(0) as u32);
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn export(path: &Path, geom: &Geom, textures: &[Texture]) -> Result<(), String> {
    let mut buf = Buffer::default();
    let (mut primitives, mut materials, mut images) = (Vec::new(), Vec::new(), Vec::new());
    let mut image_cache: HashMap<(usize, bool, bool), usize> = HashMap::new();

    for part in geom.parts.iter().filter(|p| !p.idx.is_empty()) {
        let m = &part.mat;
        let mut pbr = json!({"metallicFactor": 0.0, "roughnessFactor": 1.0});
        let tint = m.tint.map(|c| linear(c as f32 / 255.0));
        pbr["baseColorFactor"] = json!([tint[0], tint[1], tint[2], 1.0]);
        if let Some(t) = m.tex {
            let key = (t, m.invert_alpha, m.blend == Blend::Add);
            let id = match image_cache.get(&key) {
                Some(&id) => id,
                None => {
                    let png = png_bytes(&textures[t], key.1, key.2)?;
                    let view = buf.view(&png);
                    images.push(json!({"bufferView": view, "mimeType": "image/png"}));
                    image_cache.insert(key, images.len() - 1);
                    images.len() - 1
                }
            };
            pbr["baseColorTexture"] = json!({"index": id});
        }
        let mode = match m.blend {
            Blend::Opaque => "OPAQUE",
            Blend::Cutout => "MASK",
            Blend::Alpha | Blend::Add => "BLEND",
        };
        materials.push(json!({"name": m.role, "doubleSided": true, "alphaMode": mode,
            "pbrMetallicRoughness": pbr, "extensions": {"KHR_materials_unlit": {}}}));

        let colours: Vec<[f32; 4]> = part.col.iter().map(|c| [linear(c[0]), linear(c[1]), linear(c[2]), 1.0]).collect();
        let position = buf.floats(&part.pos, "VEC3");
        let uv = buf.floats(&part.uv, "VEC2");
        let colour = buf.floats(&colours, "VEC4");
        let indices = buf.indices(&part.idx);
        primitives.push(json!({"attributes": {"POSITION": position, "TEXCOORD_0": uv, "COLOR_0": colour},
            "indices": indices, "material": materials.len() - 1}));
    }

    while buf.bin.len() % 4 != 0 {
        buf.bin.push(0);
    }
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "CityTweaker"},
        "extensionsUsed": ["KHR_materials_unlit"],
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": geom.name}],
        "meshes": [{"name": geom.name, "primitives": primitives}],
        "materials": materials,
        "accessors": buf.accessors,
        "bufferViews": buf.views,
        "buffers": [{"byteLength": buf.bin.len()}],
    });
    // glTF forbids empty arrays, so these only exist when there are textures.
    if !images.is_empty() {
        doc["textures"] = (0..images.len()).map(|i| json!({"source": i})).collect();
        doc["images"] = Value::Array(images);
    }

    let out = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gltf")) {
        doc["buffers"][0]["uri"] = json!(format!("data:application/octet-stream;base64,{}", base64(&buf.bin)));
        serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?
    } else {
        let mut text = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
        while text.len() % 4 != 0 {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + 8 + buf.bin.len();
        let mut glb = Vec::with_capacity(total);
        for word in [0x4654_6C67u32, 2, total as u32, text.len() as u32, 0x4E4F_534A] {
            glb.extend_from_slice(&word.to_le_bytes());
        }
        glb.extend_from_slice(&text);
        for word in [buf.bin.len() as u32, 0x004E_4942] {
            glb.extend_from_slice(&word.to_le_bytes());
        }
        glb.extend_from_slice(&buf.bin);
        glb
    };
    std::fs::write(path, out).map_err(|e| e.to_string())
}
