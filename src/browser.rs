//! Full-screen asset browser: every texture and model of the city in a searchable grid.
use crate::city::{Blend, City, Geom};
use bevy::math::{Quat, Vec3};
use bevy_egui::egui;
use std::collections::{HashMap, HashSet};

const CELL: f32 = 128.0;
/// Room under a thumbnail for two lines of text.
const LABEL: f32 = 34.0;
/// Model thumbnails drawn per frame, so scrolling stays smooth.
const RENDERS_PER_FRAME: usize = 6;

#[derive(Clone, Copy, PartialEq)]
pub enum Asset {
    Texture(usize),
    Geometry(usize),
}

pub enum Action {
    ViewModel(usize),
    /// Index into `city.objects`.
    GoTo(usize),
    ExportModel(usize, String),
    ReplaceModel(String),
    ExportTexture(usize),
    ReplaceTexture(usize),
    Pcsx2(usize),
}

struct Entry {
    asset: Asset,
    title: String,
    /// Lower case text the search runs over.
    text: String,
}

pub struct State {
    pub query: String,
    pub textures: bool,
    pub geometry: bool,
    entries: Vec<Entry>,
    shown: Vec<usize>,
    built_for: Option<u32>,
    searched: Option<(String, bool, bool)>,
    models: HashMap<usize, egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            query: String::new(),
            textures: true,
            geometry: true,
            entries: Vec::new(),
            shown: Vec::new(),
            built_for: None,
            searched: None,
            models: HashMap::new(),
        }
    }
}

/// Subsequence match, higher is better. Runs and starts of words count extra.
fn score(text: &str, term: &str) -> Option<i32> {
    // A plain substring beats any scattered match.
    if let Some(at) = text.find(term) {
        return Some(1000 - at.min(500) as i32);
    }
    let mut wanted = term.chars().peekable();
    let (mut total, mut previous, mut last_hit) = (0, ' ', false);
    for c in text.chars() {
        let hit = wanted.peek() == Some(&c);
        if hit {
            wanted.next();
            total += 1 + if last_hit { 5 } else { 0 } + if previous.is_alphanumeric() { 0 } else { 3 };
        }
        (previous, last_hit) = (c, hit);
        if wanted.peek().is_none() {
            return Some(total);
        }
    }
    None
}

fn index(city: &City) -> Vec<Entry> {
    // Textures have no names of their own, so they are also found by the models using them.
    let mut users: Vec<Vec<&str>> = vec![Vec::new(); city.textures.len()];
    let mut names = HashSet::new();
    let mut models = Vec::new();
    for (i, g) in city.geoms.iter().enumerate() {
        // Sectors and lighting sets repeat models under the same name.
        if names.insert(g.name.as_str()) {
            models.push(Entry { asset: Asset::Geometry(i), title: g.name.clone(), text: g.name.to_lowercase() });
        }
        for part in &g.parts {
            let frames = part.mat.anim.into_iter().flat_map(|a| city.animations[a].frames.iter().copied());
            for t in part.mat.tex.into_iter().chain(part.mat.detail.map(|d| d.0)).chain(frames) {
                if users[t].len() < 24 && !users[t].contains(&g.name.as_str()) {
                    users[t].push(&g.name);
                }
            }
        }
    }
    for part in &city.sky {
        if let Some(t) = part.mat.tex {
            if !users[t].contains(&"sky dome") {
                users[t].push("sky dome");
            }
        }
    }
    models.sort_by(|a, b| a.title.cmp(&b.title));
    let textures = city.textures.iter().zip(users).enumerate().map(|(i, (t, used))| Entry {
        asset: Asset::Texture(i),
        title: used.first().map_or_else(|| t.label.clone(), |n| n.to_string()),
        text: format!("{} {}", t.label, used.join(" ")).to_lowercase(),
    });
    textures.chain(models).collect()
}

/// A small software render: orthographic, textured, with simple shading.
fn render(geom: &Geom, city: &City) -> egui::ColorImage {
    const N: usize = CELL as usize;
    let turn = Quat::from_rotation_x(0.45) * Quat::from_rotation_y(-0.6);
    let centre = (geom.min + geom.max) * 0.5;
    let project = |p: [f32; 3]| turn * (Vec3::from_array(p) - centre);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in geom.parts.iter().flat_map(|p| &p.pos) {
        let v = project(*p);
        (low, high) = (low.min(v), high.max(v));
    }
    let scale = (N as f32 - 8.0) / (high.x - low.x).max(high.y - low.y).max(0.001);
    let middle = (low + high) * 0.5;
    let mut pixels = vec![egui::Color32::from_gray(38); N * N];
    let mut depth = vec![f32::MIN; N * N];
    for part in &geom.parts {
        let texture = part.mat.tex.map(|t| &city.textures[t]);
        let cut = matches!(part.mat.blend, Blend::Cutout | Blend::Alpha) && !part.mat.invert_alpha;
        for face in part.idx.chunks_exact(3) {
            let v = [0, 1, 2].map(|k| {
                let q = project(part.pos[face[k] as usize]) - middle;
                Vec3::new(N as f32 * 0.5 + q.x * scale, N as f32 * 0.5 - q.y * scale, q.z)
            });
            let uv = [0, 1, 2].map(|k| part.uv[face[k] as usize]);
            let area = (v[1].x - v[0].x) * (v[2].y - v[0].y) - (v[2].x - v[0].x) * (v[1].y - v[0].y);
            if area.abs() < 1e-4 {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|k| project(part.pos[face[k] as usize]));
            let shade = 0.45 + 0.55 * (b - a).cross(c - a).normalize_or_zero().dot(Vec3::new(0.3, 0.5, 0.8).normalize()).abs();
            let range = |f: fn(&Vec3) -> f32| {
                let lo = v.iter().map(f).fold(f32::MAX, f32::min).max(0.0) as usize;
                let hi = v.iter().map(f).fold(f32::MIN, f32::max).ceil().clamp(0.0, N as f32) as usize;
                lo..hi
            };
            for y in range(|p| p.y) {
                for x in range(|p| p.x) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let edge = |i: usize, j: usize| ((v[i].x - px) * (v[j].y - py) - (v[j].x - px) * (v[i].y - py)) / area;
                    let w = [edge(1, 2), edge(2, 0), edge(0, 1)];
                    if w.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    let z = w[0] * v[0].z + w[1] * v[1].z + w[2] * v[2].z;
                    if z <= depth[y * N + x] {
                        continue;
                    }
                    let texel = texture.map_or([160, 160, 160, 255], |t| {
                        let at = |k: usize, size: usize| {
                            let s = w[0] * uv[0][k] + w[1] * uv[1][k] + w[2] * uv[2][k];
                            ((s.rem_euclid(1.0) * size as f32) as usize).min(size - 1)
                        };
                        let i = (at(1, t.h) * t.w + at(0, t.w)) * 4;
                        [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
                    });
                    if cut && texel[3] < 128 {
                        continue;
                    }
                    depth[y * N + x] = z;
                    let lit = |c: u8| (c as f32 * shade) as u8;
                    pixels[y * N + x] = egui::Color32::from_rgb(lit(texel[0]), lit(texel[1]), lit(texel[2]));
                }
            }
        }
    }
    egui::ColorImage::new([N, N], pixels)
}

pub fn show(
    ui: &mut egui::Ui,
    city: &City,
    generation: u32,
    state: &mut State,
    thumbnails: &mut HashMap<usize, egui::TextureHandle>,
) -> Option<Action> {
    if state.built_for != Some(generation) {
        state.entries = index(city);
        state.models.clear();
        state.searched = None;
        state.built_for = Some(generation);
    }
    ui.horizontal(|ui| {
        let search = egui::TextEdit::singleline(&mut state.query).desired_width(320.0).hint_text("Search...");
        ui.add(search);
        ui.toggle_value(&mut state.textures, "Textures");
        ui.toggle_value(&mut state.geometry, "Geometry");
        ui.label(format!("{} assets", state.shown.len()));
    });
    ui.separator();
    let wanted = (state.query.to_lowercase(), state.textures, state.geometry);
    let changed = state.searched.as_ref() != Some(&wanted);
    if changed {
        let terms: Vec<&str> = wanted.0.split_whitespace().collect();
        let mut found: Vec<(i32, usize)> = state
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match e.asset {
                Asset::Texture(_) => wanted.1,
                Asset::Geometry(_) => wanted.2,
            })
            .filter_map(|(i, e)| Some((terms.iter().map(|t| score(&e.text, t)).sum::<Option<i32>>()?, i)))
            .collect();
        found.sort_by_key(|&(score, i)| (-score, i));
        state.shown = found.into_iter().map(|(_, i)| i).collect();
        state.searched = Some(wanted);
    }

    let mut action = None;
    let mut renders = 0;
    let spacing = ui.spacing().item_spacing.x;
    let columns = (((ui.available_width() - 16.0) / (CELL + spacing)) as usize).max(1);
    let rows = state.shown.len().div_ceil(columns);
    let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
    if changed {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    // Only the rows on screen are laid out.
    scroll.show_rows(ui, CELL + LABEL, rows, |ui, visible| {
        for row in visible {
            ui.horizontal(|ui| {
                for &i in state.shown.iter().skip(row * columns).take(columns) {
                    let entry = &state.entries[i];
                    // Keyed by asset, so an open menu stays with it while scrolling.
                    ui.push_id(i, |ui| ui.allocate_ui(egui::vec2(CELL, CELL + LABEL), |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(CELL);
                            ui.set_height(CELL + LABEL);
                            let (slot, response) = ui.allocate_exact_size(egui::Vec2::splat(CELL), egui::Sense::click());
                            let picture = match entry.asset {
                                Asset::Texture(id) => {
                                    let t = &city.textures[id];
                                    let handle = thumbnails.entry(id).or_insert_with(|| {
                                        let image = egui::ColorImage::from_rgba_unmultiplied([t.w, t.h], &t.rgba);
                                        ui.ctx().load_texture(format!("tex{id}"), image, egui::TextureOptions::LINEAR)
                                    });
                                    let k = CELL / t.w.max(t.h).max(1) as f32;
                                    Some((handle.id(), egui::vec2(t.w as f32 * k, t.h as f32 * k)))
                                }
                                Asset::Geometry(id) => {
                                    if !state.models.contains_key(&id) {
                                        if renders < RENDERS_PER_FRAME {
                                            renders += 1;
                                            let image = render(&city.geoms[id], city);
                                            let handle = ui.ctx().load_texture(format!("geom{id}"), image, egui::TextureOptions::LINEAR);
                                            state.models.insert(id, handle);
                                        } else {
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                    state.models.get(&id).map(|h| (h.id(), egui::Vec2::splat(CELL)))
                                }
                            };
                            if let Some((id, size)) = picture {
                                egui::Image::new((id, size)).paint_at(ui, egui::Rect::from_center_size(slot.center(), size));
                            }
                            if response.hovered() {
                                ui.painter().rect_stroke(slot, 2.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                            }
                            let tip = match entry.asset {
                                Asset::Texture(id) => format!("Texture: {}", city.textures[id].label),
                                Asset::Geometry(_) => format!("Model: {}", entry.title),
                            };
                            let response = response.on_hover_text(tip);
                            egui::Popup::menu(&response).show(|ui| match entry.asset {
                                Asset::Texture(id) => {
                                    if ui.button("Export texture").clicked() {
                                        action = Some(Action::ExportTexture(id));
                                    }
                                    if ui.button("Replace texture").clicked() {
                                        action = Some(Action::ReplaceTexture(id));
                                    }
                                    if ui.button("Export PCSX2 replacement").clicked() {
                                        action = Some(Action::Pcsx2(id));
                                    }
                                }
                                Asset::Geometry(id) => {
                                    if ui.button("View model...").clicked() {
                                        action = Some(Action::ViewModel(id));
                                    }
                                    let placed = city.objects.iter().position(|o| city.geoms[o.geom].name == entry.title);
                                    if ui.add_enabled(placed.is_some(), egui::Button::new("Go to in city")).clicked() {
                                        action = placed.map(Action::GoTo);
                                    }
                                    if ui.button("Export to glTF/GLB").clicked() {
                                        action = Some(Action::ExportModel(id, entry.title.clone()));
                                    }
                                    if ui.button("Replace with glTF/GLB").clicked() {
                                        action = Some(Action::ReplaceModel(entry.title.clone()));
                                    }
                                }
                            });
                            ui.add(egui::Label::new(egui::RichText::new(&entry.title).small()).truncate());
                            ui.weak(egui::RichText::new(if matches!(entry.asset, Asset::Texture(_)) { "texture" } else { "model" }).small());
                        });
                    }));
                }
            });
        }
    });
    action
}
