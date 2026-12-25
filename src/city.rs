//! City / props loading, ported from mc3_extract_models.py. Plain data, no Bevy ECS.
use crate::ai::{self, Ai};
use crate::data::Pck;
use crate::effects::{self, Effects, Lamp};
use crate::texture::{self, Texture};
use bevy::math::{Mat3, Mat4, Vec3, Vec4};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Blend {
    Opaque,
    Cutout,
    Alpha,
    Add,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MatDesc {
    pub tex: Option<usize>,
    /// Road detail texture and its UV scale (f32 bits).
    pub detail: Option<(usize, u32, u32)>,
    pub tint: [u8; 3],
    pub blend: Blend,
    /// Window wall: the texture alpha marks the glass.
    pub invert_alpha: bool,
    pub role: &'static str,
    /// Flip-book in `City::animations`.
    pub anim: Option<usize>,
    /// Flowing water.
    pub scroll: bool,
}

/// An animated texture, as stored in the .pck.
pub struct Animation {
    pub frames: Vec<usize>,
    pub fps: f32,
}

#[derive(Clone)]
pub struct Part {
    pub pos: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub col: Vec<[f32; 4]>,
    pub idx: Vec<u32>,
    pub mat: MatDesc,
}

pub struct Geom {
    pub name: String,
    pub parts: Vec<Part>,
    pub min: Vec3,
    pub max: Vec3,
}

pub struct Object {
    pub geom: usize,
    pub transform: Mat4,
    /// From the garage props file.
    pub garage: bool,
}

pub const MAX_LIGHTS: usize = 3;

/// A city's global_lighting.gt: one ambient colour and a few directional lights.
#[derive(Clone, Default, Debug)]
pub struct Lighting {
    pub ambient: Vec3,
    /// (colour, direction the light travels).
    pub directional: Vec<(Vec3, Vec3)>,
}

fn parse_lighting(text: &str) -> Option<Lighting> {
    let mut out = Lighting::default();
    let mut found = false;
    for block in text.split('}') {
        let Some((kind, body)) = block.split_once('{') else { continue };
        let words: Vec<&str> = body.split_whitespace().collect();
        let read = |key: &str| {
            let i = words.iter().position(|w| *w == key)?;
            let v: Vec<f32> = words.get(i + 1..i + 4)?.iter().filter_map(|w| w.parse().ok()).collect();
            (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
        };
        let Some(colour) = read("color:") else { continue };
        match kind.trim() {
            "ambient" => out.ambient = colour,
            "directional" if out.directional.len() < MAX_LIGHTS => {
                let Some(direction) = read("direction:") else { continue };
                out.directional.push((colour, direction.normalize_or_zero()));
            }
            _ => continue,
        }
        found = true;
    }
    found.then_some(out)
}

/// `file` below the assets/city folder, looked for in the folders above the .pck.
fn find_city_file(pck: &Path, file: &Path) -> Option<PathBuf> {
    pck.ancestors()
        .skip(1)
        .take(6)
        .flat_map(|dir| [dir.join("assets/city"), dir.join("city"), dir.to_path_buf()])
        .map(|dir| dir.join(file))
        .find(|p| p.is_file())
}

fn load_ai(pck: &Path, warnings: &mut Vec<String>) -> Ai {
    let mut ai = Ai::default();
    let stem = pck.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let Some((city, _)) = stem.split_once('_') else { return ai };
    let read = |name: String| find_city_file(pck, &Path::new(city).join(name)).and_then(|p| std::fs::read(p).ok());
    match read(format!("{city}_city.aib")).and_then(|d| ai::parse_aib(&d)) {
        Some((roads, trains)) => (ai.roads, ai.trains) = (roads, trains),
        None => warnings.push(format!("assets/city/{city}/{city}_city.aib not found or unreadable")),
    }
    match read(format!("{city}.graph")) {
        Some(d) => ai.peds = ai::parse_graph(&String::from_utf8_lossy(&d)),
        None => warnings.push(format!("assets/city/{city}/{city}.graph not found")),
    }
    ai
}

/// "sd_midnight_clear.pck" uses <assets>/city/sd/midnight_clear/global_lighting.gt, looked
/// for in the folders above the .pck.
fn load_lighting(pck: &Path, warnings: &mut Vec<String>) -> Option<Lighting> {
    let stem = pck.file_stem()?.to_str()?.to_ascii_lowercase();
    let (city, condition) = stem.split_once('_')?;
    let file = Path::new(city).join(condition).join("global_lighting.gt");
    let found = find_city_file(pck, &file);
    let lighting = found.and_then(|p| parse_lighting(&std::fs::read_to_string(p).ok()?));
    if lighting.is_none() {
        warnings.push(format!("assets/city/{city}/{condition}/global_lighting.gt not found or unreadable"));
    }
    lighting
}

#[derive(Default)]
pub struct City {
    pub effects: Effects,
    pub lamps: Vec<Lamp>,
    pub animations: Vec<Animation>,
    pub ai: Ai,
    pub lighting: Option<Lighting>,
    pub name: String,
    pub textures: Vec<Texture>,
    pub geoms: Vec<Geom>,
    pub objects: Vec<Object>,
    pub sky: Vec<Part>,
    pub clear: [f32; 3],
    pub warnings: Vec<String>,
}

/// City .pck files (resource type 0x43) below the game folder.
pub fn find_cities(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 5 {
                    walk(&path, depth + 1, out);
                }
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pck")) {
                let mut head = [0u8; 8];
                let read = std::fs::File::open(&path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
                if read.is_ok() && u32::from_le_bytes(head[4..8].try_into().unwrap()) == 0x43 {
                    out.push(path);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out.sort();
    out
}

#[derive(Default)]
struct Batch {
    pos: Vec<Vec3>,
    uv: Vec<[i32; 4]>,
    pal: Option<Vec<u8>>,
}

/// Walks one VIF packet and returns its vertex batches.
fn parse_batches(p: Pck, start: usize, qwords: usize) -> Vec<Batch> {
    let end = (start + qwords * 16).min(p.len());
    let mut pos = start;
    let mut out: Vec<Batch> = Vec::new();
    let (mut scale, mut row, mut stmask, mut mode) = (None, [0i32; 4], 0u32, 0u32);
    let mut current = false;
    // STCYCL: cycle length and write length.
    let (mut cl, mut wl) = (1usize, 1usize);
    while pos + 4 < end {
        let w = p.u32(pos);
        let code = (w >> 24) & 0x7f;
        let num = ((w >> 16) & 0xff) as usize;
        if code & 0x60 != 0x60 {
            match code {
                0x20 => { stmask = p.u32(pos + 4); pos += 8; }
                0x30 | 0x31 => {
                    if code == 0x30 {
                        for i in 0..4 { row[i] = p.u32(pos + 4 + i * 4) as i32; }
                    }
                    pos += 20;
                }
                0x01 => { cl = (w & 0xff) as usize; wl = ((w >> 8) & 0xff) as usize; pos += 4; }
                0x05 => { mode = w & 3; pos += 4; }
                0 | 2..=4 | 0x10 | 0x11 | 0x14 | 0x15 | 0x17 | 0x32 | 0x33 => pos += 4,
                _ => break,
            }
            continue;
        }
        let (vn, vl) = ((code >> 2) & 3, code & 3);
        let comps = vn as usize + 1;
        let bits = [32, 16, 8, 5][vl as usize];
        // "Filling write" (WL > CL): `num` vertices are written from fewer elements.
        let reads = if cl > 0 && wl > cl { cl * (num / wl) + (num % wl).min(cl) } else { num };
        let size = if vl != 3 { (comps * bits * reads + 31) / 32 * 4 } else { (16 * reads + 31) / 32 * 4 };
        let body = pos + 4;
        if body + size > p.len() {
            break;
        }
        let masked = (code >> 4) & 1 == 1;
        let unsigned = (w >> 14) & 1 == 1;
        let count = out.last().map_or(0, |b| b.pos.len());
        let same = current && num == count;
        if vn == 0 && vl == 0 && num == 2 && !masked {
            let f = p.f32(body);
            scale = (f > 0.0 && f < 1.0).then_some(f);
            current = false;
        } else if masked {
            if vn == 2 && vl == 2 && stmask == 0x4040_4040 && same {
                let b = out.last_mut().unwrap();
                if b.pal.is_none() { b.pal = Some(vec![row[3] as u8; num]); }
            }
        } else if vn == 3 && vl == 2 && same && out.last().unwrap().pal.is_none() {
            out.last_mut().unwrap().pal = Some((0..num).map(|i| p.u8(body + i.min(reads.saturating_sub(1)) * 4 + 3)).collect());
        } else if vn == 2 && vl == 1 && num >= 3 {
            let mut acc = [row[0], row[1], row[2]];
            let mut verts = Vec::with_capacity(num);
            for i in 0..num {
                let mut v = [0i32; 3];
                for c in 0..3 {
                    let raw = p.u16(body + i * 6 + c * 2) as i16 as i32;
                    v[c] = match mode {
                        1 => raw + row[c],
                        2 => { acc[c] += raw; acc[c] }
                        _ => raw,
                    };
                }
                verts.push(Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32) * scale.unwrap_or(1.0));
            }
            out.push(Batch { pos: verts, ..Default::default() });
            current = true;
        } else if same && out.last().unwrap().uv.is_empty() {
            let b = out.last_mut().unwrap();
            if vl == 1 && (vn == 1 || vn == 3) {
                for i in 0..num {
                    let mut uv = [0i32; 4];
                    for c in 0..comps { uv[c] = p.u16(body + (i * comps + c) * 2) as i16 as i32; }
                    b.uv.push(uv);
                }
            } else if vl == 2 && vn == 1 {
                let mut acc = [row[0], row[1]];
                for i in 0..num {
                    let mut uv = [0i32; 4];
                    for c in 0..2 {
                        let byte = p.u8(body + i * 2 + c);
                        let raw = if unsigned { byte as i32 } else { byte as i8 as i32 };
                        uv[c] = match mode {
                            1 => raw + row[c],
                            2 => { acc[c] += raw; acc[c] }
                            _ => raw,
                        };
                    }
                    b.uv.push(uv);
                }
            }
        }
        pos += 4 + size;
    }
    out
}

struct Chunk {
    shader: usize,
    pos: Vec<Vec3>,
    uv: Vec<[f32; 2]>,
    uv2: Vec<[f32; 2]>,
    /// Palette index embedded in the vertex data (V4-8 / V3-8).
    embedded: Vec<Option<u8>>,
    /// (packet number, first vertex, vertex count), for the CPV sets.
    packets: Vec<(usize, usize, usize)>,
    faces: Vec<[u32; 3]>,
}

/// rmcModelGeom -> one chunk per shader.
fn read_model(p: Pck, m: usize) -> Vec<Chunk> {
    let count = p.u16(m + 8) as usize;
    let (Some(shaders), Some(geoms)) = (p.ptr(m + 12), p.ptr(m + 16)) else { return Vec::new() };
    if count == 0 || count >= 256 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..count {
        let mut c = Chunk { shader: p.u16(shaders + i * 2) as usize, pos: vec![], uv: vec![], uv2: vec![], embedded: vec![], packets: vec![], faces: vec![] };
        let packets = p.u16(geoms + 8 * i + 4) as usize;
        let Some(list) = p.ptr(geoms + 8 * i) else { continue };
        if packets >= 256 {
            continue;
        }
        for k in 0..packets {
            let qwords = p.u16(list + 8 * k + 4) as usize;
            let Some(data) = p.ptr(list + 8 * k) else { continue };
            if qwords == 0 || qwords >= 4096 {
                continue;
            }
            let packet_start = c.pos.len();
            for b in parse_batches(p, data, qwords) {
                let base = c.pos.len() as u32;
                let n = b.pos.len();
                let has_uv = b.uv.len() == n;
                for j in 0..n {
                    let u = if has_uv { b.uv[j] } else { [0; 4] };
                    c.uv.push([(u[0] & !1) as f32 / 4096.0, u[1] as f32 / 4096.0]);
                    c.uv2.push([u[2] as f32 / 4096.0, u[3] as f32 / 4096.0]);
                    c.embedded.push(b.pal.as_ref().filter(|x| x.len() == n).map(|x| x[j]));
                    // Low bit of u = strip restart flag; winding alternates from the batch start.
                    if j >= 2 && !(has_uv && u[0] & 1 == 1) {
                        let j = base + j as u32;
                        c.faces.push(if (j - base) % 2 == 0 { [j - 2, j - 1, j] } else { [j - 1, j - 2, j] });
                    }
                }
                c.pos.extend(b.pos);
            }
            c.packets.push((k, packet_start, c.pos.len() - packet_start));
        }
        if !c.pos.is_empty() {
            out.push(c);
        }
    }
    out
}

/// Palette index per vertex from CPV set `set` of model `m`.
fn cpv_set(p: Pck, m: usize, chunk_index: usize, chunk: &Chunk, set: usize) -> Option<Vec<u8>> {
    if set >= p.u16(m + 10) as usize {
        return None;
    }
    let table = p.ptr(p.ptr(m + 20)? + 4 * set)?;
    let array = p.ptr(table + 8 * chunk_index + 4)?;
    let mut out = vec![0; chunk.pos.len()];
    for &(k, start, len) in &chunk.packets {
        let at = p.ptr(array + 4 * k)?;
        out[start..start + len].copy_from_slice(p.0.get(at..at + len)?);
    }
    Some(out)
}

fn colours(p: Pck, model: usize, index: usize, chunk: &Chunk, set: usize, palette: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let indices = cpv_set(p, model, index, chunk, set)
        .or_else(|| cpv_set(p, model, index, chunk, 0))
        .or_else(|| chunk.embedded.iter().copied().collect::<Option<Vec<u8>>>());
    match indices {
        Some(ix) if palette.len() == 256 => ix.iter().map(|&i| palette[i as usize]).collect(),
        _ => vec![[1.0; 4]; chunk.pos.len()],
    }
}

fn load_palette(p: Pck) -> Vec<[f32; 4]> {
    let Some(at) = p.ptr(0x80 + 44) else { return Vec::new() };
    (0..256).map(|i| [p.f32(at + i * 16), p.f32(at + i * 16 + 4), p.f32(at + i * 16 + 8), 1.0]).collect()
}

/// Decodes textures on demand and merges identical images.
struct Textures<'a> {
    p: Pck<'a>,
    ppf: &'a [u8],
    pages: Vec<usize>,
    starts: HashSet<usize>,
    by_tex0: HashMap<usize, Option<usize>>,
    by_content: HashMap<Vec<u8>, usize>,
    missing: usize,
    /// Textures the see-through shader uses somewhere in the city (railings, fences, foliage).
    see_through: HashSet<usize>,
}

impl<'a> Textures<'a> {
    fn new(p: Pck<'a>, ppf: &'a [u8]) -> Self {
        Self { p, ppf, pages: texture::load_pages(ppf), starts: texture::chain_starts(p), by_tex0: HashMap::new(), by_content: HashMap::new(), missing: 0, see_through: HashSet::new() }
    }

    /// Follows a texture object (or a reference to one) to its TEX0.
    fn resolve(&self, mut object: usize) -> Option<usize> {
        for _ in 0..4 {
            match self.p.u8(object + 4) {
                0 if self.starts.contains(&(object + 16)) => return Some(object + 16),
                2 => object = self.p.ptr(object + 12)?,
                _ => return None,
            }
        }
        None
    }

    fn get(&mut self, object: Option<usize>, all: &mut Vec<Texture>) -> Option<usize> {
        let tex0 = self.resolve(object?)?;
        if let Some(&id) = self.by_tex0.get(&tex0) {
            return id;
        }
        let id = texture::decode(self.p, tex0, self.ppf, &self.pages).map(|t| {
            let mut key = t.rgba.clone();
            key.extend_from_slice(&(t.w as u32).to_le_bytes());
            match self.by_content.get(&key) {
                // Same picture from different data: PCSX2 needs both sets of names.
                Some(&i) => {
                    for name in t.pcsx2 {
                        if !all[i].pcsx2.contains(&name) {
                            all[i].pcsx2.push(name);
                        }
                    }
                    i
                }
                None => {
                    all.push(t);
                    self.by_content.insert(key, all.len() - 1);
                    all.len() - 1
                }
            }
        });
        if id.is_none() {
            self.missing += 1;
        }
        self.by_tex0.insert(tex0, id);
        id
    }

    /// Main texture of a shader: +8, or the first entry of the array at +0x10.
    fn of_shader(&mut self, s: usize, all: &mut Vec<Texture>) -> Option<usize> {
        if let Some(id) = self.get(self.p.ptr(s + 8), all) {
            return Some(id);
        }
        let array = self.p.ptr(s + 0x10)?;
        self.get(self.p.ptr(array), all)
    }
}

/// Shader type 20 plays a list of textures: +12 frames per second, +16 count, +20 array.
fn animation(tex: &mut Textures, s: usize, city_textures: &mut Vec<Texture>, animations: &mut Vec<Animation>) -> Option<usize> {
    let p = tex.p;
    if p.u8(s + 4) & 0x7f != 20 {
        return None;
    }
    let (fps, count, array) = (p.f32(s + 12), p.u16(s + 16) as usize, p.ptr(s + 20)?);
    let frames: Vec<usize> = (0..count.min(256)).filter_map(|i| tex.get(p.ptr(array + 4 * i), city_textures)).collect();
    if frames.len() < 2 || !(0.0..=60.0).contains(&fps) {
        return None;
    }
    let same = animations.iter().position(|a| a.frames == frames && a.fps == fps);
    Some(same.unwrap_or_else(|| {
        animations.push(Animation { frames, fps });
        animations.len() - 1
    }))
}

fn shader_at(p: Pck, group: usize, index: usize) -> Option<usize> {
    if index >= p.u16(group + 8) as usize {
        return None;
    }
    p.ptr(p.ptr(group + 4)? + 4 * index)
}

fn tint_at(p: Pck, o: usize) -> [u8; 3] {
    let v = p.vec3(o);
    if v.to_array().iter().all(|x| (0.0..=255.5).contains(x)) {
        v.to_array().map(|x| x.min(255.0) as u8)
    } else {
        [255; 3]
    }
}

fn clear_fraction(t: &Texture) -> f32 {
    t.rgba.chunks(4).filter(|c| c[3] < 128).count() as f32 / (t.w * t.h) as f32
}

fn dark_fraction(t: &Texture) -> f32 {
    t.rgba.chunks(4).filter(|c| (c[0] as u32 + c[1] as u32 + c[2] as u32) < 75).count() as f32 / (t.w * t.h) as f32
}

fn vertex_normals(pos: &[Vec3], faces: &[[u32; 3]]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; pos.len()];
    for f in faces {
        let [a, b, c] = f.map(|i| i as usize);
        let fnormal = (pos[b] - pos[a]).cross(pos[c] - pos[a]);
        n[a] += fnormal;
        n[b] += fnormal;
        n[c] += fnormal;
    }
    n.iter().map(|v| v.normalize_or_zero()).collect()
}

/// Is any face centre of `a` lying on a parallel face of `b`?
fn lies_on(a: &Chunk, b: &Chunk) -> bool {
    let tri = |c: &Chunk, f: &[u32; 3]| f.map(|i| c.pos[i as usize]);
    let step = (a.faces.len() / 300).max(1);
    a.faces.iter().step_by(step).any(|f| {
        let [x, y, z] = tri(a, f);
        let normal = (y - x).cross(z - x).normalize_or_zero();
        let point = (x + y + z) / 3.0;
        normal != Vec3::ZERO && b.faces.iter().any(|g| {
            let [q, r, s] = tri(b, g);
            if point.cmplt(q.min(r).min(s) - 0.03).any() || point.cmpgt(q.max(r).max(s) + 0.03).any() {
                return false;
            }
            let (e1, e2, w) = (r - q, s - q, point - q);
            let m = e1.cross(e2).normalize_or_zero();
            if m.dot(normal).abs() < 0.95 || m.dot(w).abs() > 0.02 {
                return false;
            }
            let (d00, d01, d11) = (e1.dot(e1), e1.dot(e2), e2.dot(e2));
            let den = d00 * d11 - d01 * d01;
            if den.abs() < 1e-14 {
                return false;
            }
            let (d20, d21) = (w.dot(e1), w.dot(e2));
            let (v, u) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
            v >= -1e-4 && u >= -1e-4 && v + u <= 1.0001
        })
    })
}

fn part(pos: Vec<Vec3>, uv: &[[f32; 2]], col: Vec<[f32; 4]>, faces: &[[u32; 3]], mat: MatDesc) -> Part {
    Part {
        pos: pos.iter().map(|v| v.to_array()).collect(),
        // Textures are decoded upright, the game's v runs the other way.
        uv: uv.iter().map(|t| [t[0], 1.0 - t[1]]).collect(),
        col,
        idx: faces.iter().flatten().copied().collect(),
        mat,
    }
}

pub fn geom(name: String, parts: Vec<Part>) -> Geom {
    let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
    for v in parts.iter().flat_map(|p| &p.pos) {
        min = min.min(Vec3::from_array(*v));
        max = max.max(Vec3::from_array(*v));
    }
    Geom { name, parts, min, max }
}

/// Builds the render parts of one city object type, for one sector and lighting set.
fn city_geom(p: Pck, t: usize, group: usize, set: usize, offset: Vec3, pal: &[[f32; 4]], tex: &mut Textures, all: &mut Vec<Texture>, animations: &mut Vec<Animation>) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    let mut below: Vec<(Chunk, u32)> = Vec::new();
    // main, ground, hdr, alpha (slot 2 is the mirrored copy under the ground).
    for slot in [0, 1, 3, 4] {
        let Some(model) = p.ptr(t + 60 + 4 * slot) else { continue };
        for (ci, c) in read_model(p, model).into_iter().enumerate() {
            let shader = shader_at(p, group, c.shader);
            let kind = shader.map(|s| p.u8(s + 4) & 0x7f);
            let mut mat = MatDesc {
                tex: shader.and_then(|s| tex.of_shader(s, all)),
                detail: None,
                tint: [255; 3],
                blend: if slot == 4 { Blend::Cutout } else { Blend::Opaque },
                invert_alpha: false,
                anim: None,
                scroll: false,
                role: ["main", "ground", "reflection", "night glow", "foliage / fence"][slot],
            };
            let level = if slot == 1 { 0 } else {
                below.iter().filter(|(b, _)| lies_on(&c, b) || lies_on(b, &c)).map(|(_, l)| l + 1).max().unwrap_or(0)
            };
            mat.scroll = kind == Some(1);
            mat.anim = shader.and_then(|s| animation(tex, s, all, animations));
            // Surf has soft edges, which a cut-out would lose.
            if slot == 4 && mat.anim.is_some() && mat.tex.is_some_and(|id| clear_fraction(&all[id]) > 0.01) {
                mat.blend = Blend::Alpha;
            }
            let mut interior = None;
            if let (Some(s), Some(id)) = (shader, mat.tex) {
                match kind {
                    Some(2) => {
                        let variant = (p.u32(s + 4) >> 15) & 0x7f;
                        if matches!(variant, 5 | 7) {
                            mat.tint = tint_at(p, s + 12);
                        }
                        if variant == 3 {
                            // Windows and doors: alpha marks the glass, the wall around it is solid.
                            mat.blend = Blend::Opaque;
                        } else if level > 0 && slot == 0 && clear_fraction(&all[id]) > 0.01 {
                            mat.blend = Blend::Alpha;
                            mat.role = "decal";
                        } else if matches!(variant, 6 | 7) && slot != 1 && clear_fraction(&all[id]) > 0.01 {
                            mat.blend = Blend::Cutout;
                        }
                    }
                    // The plain shader is also used for windows (alpha = glass), so only cut
                    // textures that are known to be see-through.
                    Some(0) if slot != 1 && tex.see_through.contains(&id) && clear_fraction(&all[id]) > 0.01 => {
                        mat.blend = Blend::Cutout;
                    }
                    Some(16) if slot != 3 && c.uv2.iter().any(|u| *u != c.uv2[0]) => {
                        interior = tex.get(p.ptr(s + 0x0c), all).map(|i| (i, tint_at(p, s + 16)));
                        if interior.is_some() && all[id].rgba.chunks(4).any(|px| px[3] < 255) {
                            mat.blend = Blend::Cutout;
                            mat.invert_alpha = true;
                            mat.role = "window wall";
                        }
                    }
                    Some(17) => {
                        let (su, sv) = (p.f32(s + 16), p.f32(s + 20));
                        let ok = |v: f32| v > 0.01 && v < 64.0;
                        let (su, sv) = if ok(su) && ok(sv) { (su, sv) } else { (4.0, 4.0) };
                        mat.detail = tex.get(p.ptr(s + 0x0c), all).map(|d| (d, su.to_bits(), sv.to_bits()));
                    }
                    _ => {}
                }
                if slot == 3 {
                    if clear_fraction(&all[id]) >= 0.01 {
                        mat.blend = Blend::Alpha;
                    } else if dark_fraction(&all[id]) > 0.5 {
                        mat.blend = Blend::Add;
                    }
                }
            }
            let col = colours(p, model, ci, &c, set, pal);
            let mut pos: Vec<Vec3> = c.pos.iter().map(|v| *v + offset).collect();
            let normals = vertex_normals(&pos, &c.faces);
            if level > 0 {
                pos.iter_mut().zip(&normals).for_each(|(v, n)| *v += *n * 0.05 * level as f32);
            }
            // Drop duplicate faces (same material, same three corners).
            let faces: Vec<[u32; 3]> = c.faces.iter().copied().filter(|f| {
                let mut k = f.map(|i| pos[i as usize].to_array().map(|x| (x * 10000.0).round() as i64));
                k.sort_unstable();
                seen.insert((mat.clone(), k))
            }).collect();
            if let Some((id, tint)) = interior {
                // Lit rooms behind the glass, 5 cm inside the wall.
                let back = pos.iter().zip(&normals).map(|(v, n)| *v - *n * 0.05).collect();
                let m = MatDesc { tex: Some(id), detail: None, tint, blend: Blend::Opaque, invert_alpha: false, anim: None, scroll: false, role: "window interior" };
                parts.push(part(back, &c.uv2, col.clone(), &c.faces, m));
            }
            if !faces.is_empty() {
                parts.push(part(pos, &c.uv, col, &faces, mat));
            }
            if slot != 1 {
                below.push((c, level));
            }
        }
    }
    parts
}

fn load_city_objects(p: Pck, ppf: &[u8], pal: &[[f32; 4]], city: &mut City) -> Result<(), String> {
    const ROOT: usize = 0x80;
    let hoods = p.u32(ROOT + 20) as usize;
    let (Some(hood_array), Some(groups)) = (p.ptr(ROOT + 24), p.ptr(ROOT + 12)) else {
        return Err("not a city .pck".into());
    };
    if hoods == 0 || hoods >= 100 {
        return Err("not a city .pck".into());
    }
    let group_count = p.u32(ROOT + 8) as usize;
    let mut tex = Textures::new(p, ppf);
    let mut cache: HashMap<(usize, usize, usize, bool), Option<usize>> = HashMap::new();
    let mut types = HashSet::new();
    for g in 0..group_count.min(256) {
        let group = groups + 16 * g;
        for i in 0..p.u16(group + 8) as usize {
            let Some(s) = shader_at(p, group, i) else { continue };
            if p.u8(s + 4) & 0x7f == 2 && matches!((p.u32(s + 4) >> 15) & 0x7f, 6 | 7) {
                if let Some(id) = tex.of_shader(s, &mut city.textures) {
                    tex.see_through.insert(id);
                }
            }
        }
    }

    for (is_block, count_off, array_off, stride) in [(false, 12, 16, 96), (true, 4, 8, 28)] {
        for h in 0..hoods {
            let hood = hood_array + 20 * h;
            let count = p.u32(hood + count_off) as usize;
            let Some(array) = p.ptr(hood + array_off) else { continue };
            if count >= 20000 {
                continue;
            }
            for i in 0..count {
                let e = array + stride * i;
                let Some(t) = p.ptr(e + 0x0c) else { continue };
                types.insert(t);
                let sector = p.u8(e + 10) as usize;
                if sector >= group_count {
                    continue;
                }
                let set = if is_block { 0 } else {
                    let sets = (0..5).filter_map(|k| p.ptr(t + 60 + 4 * k)).map(|m| p.u16(m + 10)).max().unwrap_or(0);
                    let s = p.u16(e + 0x1c);
                    if sets > 1 && s < sets { s as usize } else { 0 }
                };
                let id = *cache.entry((t, sector, set, is_block)).or_insert_with(|| {
                    let name = p.ptr(t + 8).and_then(|n| p.name(n))?;
                    let radius = p.f32(t + 56);
                    if !(radius > 0.0 && radius < 1e5) {
                        return None;
                    }
                    // Blocks are stored around zero; their centre is in the type.
                    let offset = if is_block { p.vec3(t + 44) } else { Vec3::ZERO };
                    let parts = city_geom(p, t, groups + 16 * sector, set, offset, pal, &mut tex, &mut city.textures, &mut city.animations);
                    if parts.is_empty() {
                        return None;
                    }
                    city.geoms.push(geom(name, parts));
                    Some(city.geoms.len() - 1)
                });
                let Some(geom) = id else { continue };
                let transform = if is_block {
                    Mat4::IDENTITY
                } else {
                    // world = local @ [a; b; c] + position
                    let m = Mat3::from_cols(p.vec3(e + 0x20), p.vec3(e + 0x2c), p.vec3(e + 0x38));
                    Mat4::from_translation(p.vec3(e + 0x44)) * Mat4::from_mat3(m)
                };
                city.objects.push(Object { geom, transform, garage: false });
            }
        }
    }

    load_sky(p, &types, &mut tex, city);
    if let Some(sky) = p.ptr(ROOT + 400) {
        let c = p.vec3(sky + 176).to_array();
        if c.iter().all(|v| (0.0..=2.0).contains(v)) {
            city.clear = c;
        }
    }
    if tex.missing > 0 {
        city.warnings.push(format!("{} textures could not be located", tex.missing));
    }
    Ok(())
}

/// The sky dome: models no city type references, using the sky shader group (mcCity+16).
fn load_sky(p: Pck, types: &HashSet<usize>, tex: &mut Textures, city: &mut City) {
    let Some(group) = p.ptr(0x80 + 16) else { return };
    let shaders = p.u16(group + 8) as usize;
    let used: HashSet<usize> = types.iter().flat_map(|&t| (0..5).filter_map(move |k| p.ptr(t + 60 + 4 * k))).collect();
    let Some(vtable) = used.iter().next().map(|&m| p.u32(m)) else { return };
    for m in (0..p.len().saturating_sub(16)).step_by(4) {
        if p.u32(m) != vtable || used.contains(&m) {
            continue;
        }
        let n = p.u16(m + 8) as usize;
        let Some(ix) = p.ptr(m + 12) else { continue };
        if n == 0 || n >= 64 || (0..n).any(|i| p.u16(ix + i * 2) as usize >= shaders) {
            continue;
        }
        let layer_is_first = city.sky.is_empty();
        for c in read_model(p, m) {
            let id = shader_at(p, group, c.shader).and_then(|s| tex.of_shader(s, &mut city.textures));
            let mat = MatDesc {
                tex: id,
                detail: None,
                tint: [255; 3],
                blend: if layer_is_first { Blend::Opaque } else { Blend::Alpha },
                invert_alpha: false,
                anim: None,
                scroll: false,
                role: "sky",
            };
            let white = vec![[1.0; 4]; c.pos.len()];
            // The strips are joined by outward-facing triangles that the game never shows
            // (it is seen from inside). Drawn, they blend clouds twice along diagonals.
            let faces: Vec<[u32; 3]> = c.faces.iter().copied().filter(|f| {
                let [a, b, d] = f.map(|i| c.pos[i as usize]);
                (b - a).cross(d - a).dot(a + b + d) <= 0.0
            }).collect();
            city.sky.push(part(c.pos.clone(), &c.uv, white, &faces, mat));
        }
    }
}

fn euler_rows(a: Vec3) -> Mat3 {
    let (sx, cx) = a.x.sin_cos();
    let (sy, cy) = a.y.sin_cos();
    let (sz, cz) = a.z.sin_cos();
    Mat3::from_cols(
        Vec3::new(cy * cz, cy * sz, -sy),
        Vec3::new(sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy),
        Vec3::new(cx * sy * cz + sx * sz, cx * sy * sz - sx * cz, cx * cy),
    )
}

/// A prop type's light: its +176 record points at its own colour block, with the light's
/// place on the model at +24. Lamp models and the model-less glow sprites share the format.
fn lamp(p: Pck, t: usize) -> Option<Lamp> {
    let data = p.ptr(t + 176)?;
    if p.ptr(data + 4) != Some(data + 176) {
        return None;
    }
    let offset = p.vec3(data + 24);
    let colour = |at: usize| Vec4::new(p.f32(at), p.f32(at + 4), p.f32(at + 8), p.f32(at + 12));
    let size = p.f32(data + 164);
    (offset.is_finite() && offset.abs().max_element() < 100.0 && (0.05..=20.0).contains(&size)).then(|| Lamp {
        position: offset,
        glow: colour(data + 48),
        centre: colour(data + 64),
        size,
        street: None,
    })
}

/// mcPropManagerData: 29 counters at +16 and 29 record arrays at +132.
fn load_props(p: Pck, pal: &[[f32; 4]], garage: bool, city: &mut City) {
    const ROOT: usize = 0x80;
    let group = p.ptr(ROOT + 12);
    let mut tex = Textures::new(p, &[]);
    let mut cache: HashMap<usize, Option<usize>> = HashMap::new();
    for category in 0..29 {
        let count = p.u32(ROOT + 16 + 4 * category) as usize;
        let Some(array) = p.ptr(ROOT + 132 + 4 * category) else { continue };
        for k in 0..count.min(100_000) {
            let Some(r) = p.ptr(array + 4 * k) else { continue };
            let Some(t) = p.ptr(r + 0x0c) else { continue };
            let light = lamp(p, t);
            // A glow sprite has no model: the placement's +0x14 record starts with its position.
            if category == 0 {
                if let (Some(mut sprite), Some(at)) = (lamp(p, t), p.ptr(r + 0x14).map(|a| p.vec3(a))) {
                    if at.is_finite() && at != Vec3::ZERO {
                        sprite.position += at;
                        city.lamps.push(sprite);
                        continue;
                    }
                }
            }
            let id = *cache.entry(t).or_insert_with(|| {
                let name = p.ptr(t + 8).and_then(|n| p.name(n))?;
                let model = p.ptr(t + 180)?;
                let mut parts = Vec::new();
                for (ci, c) in read_model(p, model).into_iter().enumerate() {
                    let shader = group.and_then(|g| shader_at(p, g, c.shader));
                    let id = shader.and_then(|s| tex.of_shader(s, &mut city.textures));
                    let blend = match id {
                        _ if shader.is_some_and(|s| p.u8(s + 4) & 0x7f == 19) => Blend::Add,
                        Some(i) if name.contains("_alpha_") || (0.01..0.95).contains(&clear_fraction(&city.textures[i])) => Blend::Cutout,
                        _ => Blend::Opaque,
                    };
                    let anim = shader.and_then(|s| animation(&mut tex, s, &mut city.textures, &mut city.animations));
                    let scroll = shader.is_some_and(|s| p.u8(s + 4) & 0x7f == 1);
                    let mat = MatDesc { tex: id, detail: None, tint: [255; 3], blend, invert_alpha: false, anim, scroll, role: "prop" };
                    let col = colours(p, model, ci, &c, 0, pal);
                    parts.push(part(c.pos.clone(), &c.uv, col, &c.faces, mat));
                }
                if parts.is_empty() {
                    return None; // light sprites and invisible props
                }
                city.geoms.push(geom(name, parts));
                Some(city.geoms.len() - 1)
            });
            let Some(geom) = id else { continue };
            // Either an explicit matrix, or position + Euler angles.
            let m = Mat3::from_cols(p.vec3(r + 0x30), p.vec3(r + 0x3c), p.vec3(r + 0x48));
            let orthonormal = (m.transpose() * m).abs_diff_eq(Mat3::IDENTITY, 0.05) && (m.determinant() - 1.0).abs() < 0.05;
            let (m, at) = if orthonormal {
                (m, p.vec3(r + 0x54))
            } else {
                (euler_rows(p.vec3(r + 0x20)), p.vec3(r + 0x14))
            };
            if at.is_finite() && m.is_finite() && at.abs().max_element() < 1e5 {
                if let Some(mut light) = light {
                    let height = light.position.y;
                    light.street = city.geoms[geom].name.contains("prop_stlt").then_some(height);
                    light.position = at + m * light.position;
                    city.lamps.push(light);
                }
                city.objects.push(Object { geom, transform: Mat4::from_translation(at) * Mat4::from_mat3(m), garage });
            }
        }
    }
}

/// Finds `file` near the city: the city's folder, then up to two levels above it,
/// including subfolders (e.g. resources/city -> resources/prop). Ignores case.
fn find_near(city: &Path, file: &str) -> Option<PathBuf> {
    fn search(dir: &Path, file: &str, depth: u32) -> Option<PathBuf> {
        let mut folders = Vec::new();
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(e.path());
            } else if e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(file)) {
                return Some(e.path());
            }
        }
        if depth == 0 {
            return None;
        }
        folders.sort();
        folders.iter().find_map(|f| search(f, file, depth - 1))
    }
    city.ancestors()
        .skip(1)
        .take(3)
        .enumerate()
        .find_map(|(up, dir)| search(dir, file, up as u32 + 1))
}

/// The city's own .ppf, or else the largest one of the same city. A .ppf with fewer pages
/// than the .pck refers to is a different set, and decodes to noise.
fn load_ppf(path: &Path, needed: usize, warnings: &mut Vec<String>) -> Vec<u8> {
    let complete = |data: &[u8]| {
        let pages = texture::load_pages(data).len();
        pages > 0 && pages >= needed
    };
    let own = std::fs::read(path.with_extension("ppf")).unwrap_or_default();
    if complete(&own) {
        return own;
    }
    // "sd_dawn_clear" -> "sd_"
    let city = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.split('_').next()).map(|c| format!("{c}_").to_ascii_lowercase());
    let donor = city.and_then(|prefix| {
        std::fs::read_dir(path.parent()?)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ppf")))
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().starts_with(&prefix)))
            .filter_map(|p| Some((std::fs::metadata(&p).ok()?.len(), p)))
            .max_by_key(|(size, _)| *size)
    });
    if let Some((_, other)) = donor {
        if let Ok(data) = std::fs::read(&other) {
            if complete(&data) {
                let name = other.file_name().unwrap_or_default().to_string_lossy();
                warnings.push(format!("own .ppf is missing or incomplete: using textures from {name}"));
                return data;
            }
        }
    }
    warnings.push(format!("no .ppf with all {needed} texture pages: city textures are missing"));
    Vec::new()
}

pub fn load(path: &Path) -> Result<City, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let p = Pck(&data);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("city").to_string();
    let mut city = City { name: stem.clone(), ..Default::default() };
    city.lighting = load_lighting(path, &mut city.warnings);
    city.ai = load_ai(path, &mut city.warnings);
    city.effects = effects::load(path, &mut city.warnings);
    let ppf = load_ppf(path, texture::pages_needed(p), &mut city.warnings);
    let palette = load_palette(p);
    load_city_objects(p, &ppf, &palette, &mut city)?;
    for (suffix, garage) in [("props", false), ("garage_props", true)] {
        let file = format!("{stem}_{suffix}.pck");
        match find_near(path, &file).and_then(|found| std::fs::read(found).ok()) {
            Some(props) => load_props(Pck(&props), &palette, garage, &mut city),
            None => city.warnings.push(format!("{file} not found")),
        }
    }
    Ok(city)
}
