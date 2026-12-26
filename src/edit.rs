//! Changes to the loaded city: texture replacement (object fit) and glTF import.
//! Everything stays in memory, the game files are not written.
use crate::city::{self, Blend, City, MatDesc, Part};
use crate::texture::Texture;
use bevy::math::{Mat4, Vec3};
use image::imageops::{self, FilterType};
use image::RgbaImage;
use std::collections::HashMap;
use std::path::Path;

/// Same meaning as CSS `object-fit`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

impl Fit {
    pub const ALL: [(Fit, &'static str, &'static str); 5] = [
        (Fit::Fill, "Fill", "stretch to the texture size"),
        (Fit::Contain, "Contain", "keep the aspect ratio, transparent borders"),
        (Fit::Cover, "Cover", "keep the aspect ratio, crop the excess"),
        (Fit::None, "None", "no scaling, centred"),
        (Fit::ScaleDown, "Scale down", "like Contain, but never enlarge"),
    ];
}

/// How many times larger than the original the PCSX2 replacement can be
/// without inventing detail.
pub fn hires_scale(source: &RgbaImage, w: u32, h: u32, mode: Fit) -> u32 {
    if mode == Fit::None {
        return 1;
    }
    let (sw, sh) = source.dimensions();
    (sw / w).max(sh / h).clamp(1, (4096 / w.max(h)).max(1))
}

/// Places `source` on a `w` x `h` canvas, the size of the texture being replaced.
pub fn fit(source: &RgbaImage, w: u32, h: u32, mode: Fit) -> RgbaImage {
    let (sw, sh) = source.dimensions();
    let ratio = |a: u32, b: u32| a as f32 / b as f32;
    let contain = ratio(w, sw).min(ratio(h, sh));
    let scale = match mode {
        Fit::Fill => return imageops::resize(source, w, h, FilterType::Triangle),
        Fit::Contain => contain,
        Fit::Cover => ratio(w, sw).max(ratio(h, sh)),
        Fit::None => 1.0,
        Fit::ScaleDown => contain.min(1.0),
    };
    let nw = ((sw as f32 * scale).round() as u32).max(1);
    let nh = ((sh as f32 * scale).round() as u32).max(1);
    let scaled = if (nw, nh) == (sw, sh) { source.clone() } else { imageops::resize(source, nw, nh, FilterType::Triangle) };
    let mut canvas = RgbaImage::new(w, h);
    // Negative offsets crop.
    imageops::overlay(&mut canvas, &scaled, (w as i64 - nw as i64) / 2, (h as i64 - nh as i64) / 2);
    canvas
}

fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn to_texture(image: &gltf::image::Data, label: String) -> Result<Texture, String> {
    use gltf::image::Format;
    let channels = match image.format {
        Format::R8 => 1,
        Format::R8G8 => 2,
        Format::R8G8B8 => 3,
        Format::R8G8B8A8 => 4,
        other => return Err(format!("unsupported image format in glTF: {other:?} (use 8-bit)")),
    };
    let rgba = image
        .pixels
        .chunks_exact(channels)
        .flat_map(|p| match channels {
            1 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[0], p[0], p[1]],
            3 => [p[0], p[1], p[2], 255],
            _ => [p[0], p[1], p[2], p[3]],
        })
        .collect();
    Ok(Texture { label, w: image.width as usize, h: image.height as usize, rgba, pcsx2: Vec::new(), hires: None, source: None })
}

struct Import<'a> {
    buffers: Vec<gltf::buffer::Data>,
    images: Vec<gltf::image::Data>,
    /// glTF image index -> city texture index.
    loaded: HashMap<usize, usize>,
    textures: &'a mut Vec<Texture>,
    parts: Vec<Part>,
    file: String,
}

impl Import<'_> {
    fn node(&mut self, node: gltf::Node, parent: Mat4) -> Result<(), String> {
        let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                self.primitive(primitive, matrix)?;
            }
        }
        for child in node.children() {
            self.node(child, matrix)?;
        }
        Ok(())
    }

    fn primitive(&mut self, primitive: gltf::Primitive, matrix: Mat4) -> Result<(), String> {
        if primitive.mode() != gltf::mesh::Mode::Triangles {
            return Ok(());
        }
        let material = primitive.material();
        let pbr = material.pbr_metallic_roughness();
        let texture = pbr.base_color_texture();
        let set = texture.as_ref().map_or(0, |t| t.tex_coord());
        let tex = match &texture {
            Some(info) => {
                let index = info.texture().source().index();
                if !self.loaded.contains_key(&index) {
                    let data = self.images.get(index).ok_or("missing image in glTF")?;
                    let t = to_texture(data, format!("{} image {index} ({}x{})", self.file, data.width, data.height))?;
                    self.textures.push(t);
                    self.loaded.insert(index, self.textures.len() - 1);
                }
                self.loaded.get(&index).copied()
            }
            None => None,
        };

        let reader = primitive.reader(|b| self.buffers.get(b.index()).map(|d| &d.0[..]));
        let pos: Vec<[f32; 3]> = reader
            .read_positions()
            .ok_or("a glTF mesh has no positions")?
            .map(|p| matrix.transform_point3(Vec3::from_array(p)).to_array())
            .collect();
        let n = pos.len();
        let mut uv: Vec<[f32; 2]> = reader.read_tex_coords(set).map(|t| t.into_f32().collect()).unwrap_or_default();
        uv.resize(n, [0.0; 2]);
        // glTF vertex colours are linear, the city's are gamma space.
        let mut col: Vec<[f32; 4]> = reader
            .read_colors(0)
            .map(|c| c.into_rgba_f32().map(|c| [srgb(c[0]), srgb(c[1]), srgb(c[2]), 1.0]).collect())
            .unwrap_or_default();
        col.resize(n, [1.0; 4]);
        let idx: Vec<u32> = reader.read_indices().map(|i| i.into_u32().collect()).unwrap_or_else(|| (0..n as u32).collect());
        if idx.iter().any(|&i| i as usize >= n) {
            return Err("glTF index out of range".into());
        }

        let factor = pbr.base_color_factor();
        let tint = [0, 1, 2].map(|i| (srgb(factor[i]) * 255.0).round() as u8);
        let blend = match material.alpha_mode() {
            gltf::material::AlphaMode::Opaque => Blend::Opaque,
            gltf::material::AlphaMode::Mask => Blend::Cutout,
            gltf::material::AlphaMode::Blend => Blend::Alpha,
        };
        let mat = MatDesc { tex, detail: None, tint, blend, invert_alpha: false, anim: None, scroll: false, role: "imported" };
        self.parts.push(Part { pos, uv, col, idx, mat });
        Ok(())
    }
}

/// Replaces every variant of the model `name` with the contents of a .gltf/.glb.
pub fn replace_model(city: &mut City, name: &str, path: &Path) -> Result<usize, String> {
    let (document, buffers, images) = gltf::import(path).map_err(|e| e.to_string())?;
    let scene = document.default_scene().or_else(|| document.scenes().next()).ok_or("the glTF has no scene")?;
    let before = city.textures.len();
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut import = Import { buffers, images, loaded: HashMap::new(), textures: &mut city.textures, parts: Vec::new(), file };
    let result = scene.nodes().try_for_each(|node| import.node(node, Mat4::IDENTITY));
    let parts = import.parts;
    let result = result.and_then(|_| if parts.is_empty() { Err("the glTF has no triangles".into()) } else { Ok(()) });
    if let Err(e) = result {
        city.textures.truncate(before);
        return Err(e);
    }
    let mut count = 0;
    for g in city.geoms.iter_mut().filter(|g| g.name == name) {
        *g = city::geom(name.to_string(), parts.clone());
        count += 1;
    }
    Ok(count)
}
