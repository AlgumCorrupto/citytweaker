//! assets/tune/effects: screen colour filter, sun, stars and the glows around lamps.
use crate::city::City;
use crate::config::Config;
use crate::viewer::{CityCamera, CityEntity};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;
use std::path::Path;

/// A lamp's light sprite, from the props .pck.
pub struct Lamp {
    pub position: Vec3,
    pub glow: Vec4,
    pub centre: Vec4,
    pub size: f32,
    /// For a street lamp, the light's height above its base: it gets a cone.
    pub street: Option<f32>,
}

/// The "key value..." lines of one effect file.
type Values = HashMap<String, Vec<f32>>;

/// A decoded assets/texture/*.tex, as RGBA.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Header: width, height, format, mip count, unused (u16 each), flags (u32). Only the
/// 256-colour formats (1 P8, 14 PA8) that the glow textures use are read.
fn decode_tex(data: &[u8]) -> Option<Picture> {
    let short = |at: usize| Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
    let (width, height, format) = (short(0)? as u32, short(2)? as u32, short(4)?);
    if !matches!(format, 1 | 14) || width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }
    // Palette entries are blue, green, red, alpha; P8 has no use for the alpha.
    let palette = data.get(14..14 + 1024)?;
    let pixels = data.get(14 + 1024..14 + 1024 + (width * height) as usize)?;
    let rgba = pixels
        .iter()
        .flat_map(|&i| {
            let c = &palette[i as usize * 4..];
            [c[2], c[1], c[0], if format == 14 { c[3] } else { 255 }]
        })
        .collect();
    Some(Picture { width, height, rgba })
}

#[derive(Default)]
pub struct Effects {
    /// fx_glowstar and fx_glowcone.
    pub star: Option<Picture>,
    pub cone: Option<Picture>,
    pub filter: Values,
    pub glow: Values,
    pub sun: Values,
    pub stars: Values,
}

fn parse(text: &str) -> Values {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let key = words.next()?.to_string();
            let values: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
            (!values.is_empty()).then_some((key, values))
        })
        .collect()
}

fn one(v: &Values, key: &str, default: f32) -> f32 {
    v.get(key).and_then(|v| v.first().copied()).unwrap_or(default)
}

fn four(v: &Values, key: &str, default: Vec4) -> Vec4 {
    v.get(key).filter(|v| v.len() >= 4).map_or(default, |v| Vec4::new(v[0], v[1], v[2], v[3]))
}

impl Effects {
    /// Red, green, blue, alpha of the screen filter. The PS2 counts 128 as opaque.
    pub fn filter_colour(&self) -> Option<[u8; 4]> {
        let v = &self.filter;
        let c = |key| one(v, key, 0.0).clamp(0.0, 255.0) as u8;
        let alpha = (one(v, "color_a", 0.0) * 255.0 / 128.0).clamp(0.0, 255.0) as u8;
        (one(v, "m_drawFilter", 0.0) != 0.0 && alpha > 0).then(|| [c("color_r"), c("color_g"), c("color_b"), alpha])
    }
}

/// Reads the effect files of "<city>_<time>_<weather>.pck", looked for above the .pck.
pub fn load(pck: &Path, warnings: &mut Vec<String>) -> Effects {
    let stem = pck.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let city = stem.split('_').next().unwrap_or_default();
    let read = |name: String| {
        pck.ancestors()
            .skip(1)
            .take(6)
            .flat_map(|d| [d.join("assets/tune/effects"), d.join("tune/effects"), d.join("effects")])
            .map(|d| d.join(&name))
            .find_map(|p| std::fs::read_to_string(p).ok())
            .map(|text| parse(&text))
    };
    let glow = read(format!("{stem}.glowcondition"))
        // Not every condition has one.
        .or_else(|| (!stem.contains("midnight")).then(|| read(format!("{city}_bright.glowcondition"))).flatten())
        .or_else(|| read(format!("{city}_midnight_clear.glowcondition")));
    let sun = read(format!("{stem}.mcglow"));
    if sun.is_none() {
        warnings.push("assets/tune/effects not found for this city".into());
    }
    let mut texture = |name: &str| {
        let picture = pck
            .ancestors()
            .skip(1)
            .take(6)
            .flat_map(|d| [d.join("assets/texture"), d.join("texture")])
            .find_map(|d| std::fs::read(d.join(name)).ok())
            .and_then(|data| decode_tex(&data));
        if picture.is_none() {
            warnings.push(format!("assets/texture/{name} not found or unreadable"));
        }
        picture
    };
    Effects {
        star: texture("fx_glowstar.tex"),
        cone: texture("fx_glowcone.tex"),
        filter: read(format!("{stem}.mccolorfilter")).unwrap_or_default(),
        glow: glow.unwrap_or_default(),
        sun: sun.unwrap_or_default(),
        stars: read(format!("{stem}.mcstarfield")).unwrap_or_default(),
    }
}

#[derive(Component)]
pub struct LampSprite(Vec3);
/// A light cone, with its placement before turning to the camera.
#[derive(Component)]
pub struct Card(pub Transform);
/// A cone added under a street lamp.
#[derive(Component)]
pub struct LampCone;

pub fn cone_visibility(on: bool) -> Visibility {
    visible(on)
}
#[derive(Component)]
pub struct SunOrStar;

/// A white disc fading out; `sharp` sets how quickly.
fn disc(sharp: f32) -> Image {
    const N: usize = 64;
    let data = (0..N * N)
        .flat_map(|i| {
            let at = |k: usize| (k as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let fade = (1.0 - Vec2::new(at(i % N), at(i / N)).length()).max(0.0).powf(sharp);
            [255, 255, 255, (fade * 255.0) as u8]
        })
        .collect();
    let size = Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 };
    Image::new(size, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

fn added(texture: &Handle<Image>, colour: Vec4) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(colour.x, colour.y, colour.z, colour.w.clamp(0.0, 1.0)),
        base_color_texture: Some(texture.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        ..default()
    }
}

fn visible(on: bool) -> Visibility {
    if on { Visibility::Inherited } else { Visibility::Hidden }
}

fn image(picture: &Picture) -> Image {
    let size = Extent3d { width: picture.width, height: picture.height, depth_or_array_layers: 1 };
    let (format, usage) = (TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    Image::new(size, TextureDimension::D2, picture.rgba.clone(), format, usage)
}

/// The game places light cards of its own; these add the same card, hung downwards, to street lamps.
fn spawn_cones(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    texture: &Handle<Image>,
    city: &City,
    config: &Config,
) {
    // The trapezoid of s_prop_light_card_02x: narrow at the lamp, wide below.
    let (positions, uvs) = (
        vec![[-0.83, -0.07, 0.0], [-3.35, -8.93, 0.0], [1.08, -0.07, 0.0], [3.41, -8.93, 0.0]],
        vec![[0.373, 0.967], [0.0, 0.0], [0.712, 0.967], [1.0, 0.0]],
    );
    let near = Color::srgb(0.73, 0.78, 0.98).to_linear().to_f32_array();
    let far = Color::srgb(0.38, 0.49, 0.62).to_linear().to_f32_array();
    let mesh = meshes.add(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![near, far, near, far])
            .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 2, 1, 3])),
    );
    let mut shared: HashMap<[u32; 3], Handle<StandardMaterial>> = HashMap::new();
    for lamp in &city.lamps {
        let Some(height) = lamp.street else { continue };
        let colour = lamp.glow.truncate().extend(1.0);
        let key = [colour.x.to_bits(), colour.y.to_bits(), colour.z.to_bits()];
        let material = shared.entry(key).or_insert_with(|| materials.add(added(texture, colour))).clone();
        // Long enough to reach the road; the card above is 8.93 tall.
        let k = (height / 8.93).clamp(0.4, 1.4);
        let placed = Transform::from_translation(lamp.position).with_scale(Vec3::new(0.8 * k, k, 1.0));
        commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material), placed, visible(config.show_cones), Card(placed), LampCone, CityEntity));
    }
}

/// Turns each cone about its own axis to face the camera.
pub fn turn_cards(camera: Single<&Transform, (With<CityCamera>, Without<Card>)>, mut cards: Query<(&mut Transform, &Card)>) {
    for (mut transform, card) in &mut cards {
        let local = card.0.rotation.inverse() * (camera.translation - card.0.translation);
        transform.rotation = card.0.rotation * Quat::from_rotation_y(local.x.atan2(local.z));
    }
}

/// `sky_radius` is inside the sky dome, so the dome does not hide the sun and stars.
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    city: &City,
    config: &Config,
    sky_radius: f32,
) {
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let (soft, sharp) = (images.add(disc(2.0)), images.add(disc(5.0)));
    let fx = &city.effects;

    // The game's own textures; the drawn discs stand in if they are missing.
    let star = fx.star.as_ref().map_or_else(|| sharp.clone(), |p| images.add(image(p)));
    let cone = fx.cone.as_ref().map_or_else(|| soft.clone(), |p| images.add(image(p)));

    // Lamps: the game's star, scaled and tinted by the .glowcondition.
    let scale = 12.0 * one(&fx.glow, "starScale", 1.0);
    let tint = four(&fx.glow, "starMultiply", Vec4::ONE).truncate().extend(1.0);
    let mut shared: HashMap<[u32; 3], Handle<StandardMaterial>> = HashMap::new();
    for lamp in &city.lamps {
        let colour = lamp.glow * tint;
        let key = [colour.x.to_bits(), colour.y.to_bits(), colour.z.to_bits()];
        let material = shared.entry(key).or_insert_with(|| materials.add(added(&star, colour))).clone();
        commands.spawn((
            Mesh3d(quad.clone()),
            MeshMaterial3d(material),
            Transform::from_translation(lamp.position).with_scale(Vec3::splat(lamp.size * scale)),
            visible(config.show_glows),
            LampSprite(lamp.position),
            CityEntity,
        ));
    }

    spawn_cones(commands, meshes, materials, &cone, city, config);

    let sky = || (RenderLayers::layer(1), visible(config.show_sun), SunOrStar, CityEntity);
    // Sun (or moon). Elevation and rotation are radians; sizes are read as PS2 pixels.
    let (elevation, turn) = (one(&fx.sun, "m_sunElevation", 0.0), one(&fx.sun, "m_sunRot", 0.0));
    let direction = Vec3::new(elevation.cos() * turn.sin(), elevation.sin(), elevation.cos() * turn.cos());
    for (size, colour) in [("m_sunSize2", "m_sunColor1"), ("m_sunSize1", "m_sunColor2")] {
        let colour = four(&fx.sun, colour, Vec4::ZERO);
        let width = sky_radius * one(&fx.sun, size, 0.0) / 640.0 * 1.2;
        if colour.w > 0.0 && width > 0.0 {
            let place = Transform::from_translation(direction * sky_radius).looking_at(Vec3::ZERO, Vec3::Y);
            commands.spawn((
                Mesh3d(quad.clone()),
                MeshMaterial3d(materials.add(added(&soft, colour))),
                place.with_scale(Vec3::splat(width)),
                sky(),
            ));
        }
    }

    // Stars: the file only dims and sizes them, so their places are made up.
    let colour = four(&fx.stars, "m_colorMod", Vec4::ZERO);
    if colour.w <= 0.0 {
        return;
    }
    let mut seed = 0x2545_f491_u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let base = sky_radius * 0.0022 * (0.5 + one(&fx.stars, "m_sizeMod", 0.5));
    let (mut positions, mut uvs) = (Vec::new(), Vec::new());
    for _ in 0..1500 {
        let height = 0.12 + 0.88 * random();
        let around = random() * std::f32::consts::TAU;
        let flat = (1.0 - height * height).sqrt();
        let d = Vec3::new(flat * around.cos(), height, flat * around.sin());
        let right = d.cross(Vec3::Y).normalize_or_zero() * base * (0.5 + random());
        let up = right.cross(d);
        let at = d * sky_radius;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            positions.push((at + right * x + up * y).to_array());
            uvs.push([x * 0.5 + 0.5, y * 0.5 + 0.5]);
        }
    }
    let count = positions.len();
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(materials.add(added(&soft, colour))), Transform::default(), sky()));
}

/// Turns every lamp sprite to face the camera, a little in front of its lamp head.
pub fn face_camera(
    camera: Single<&Transform, (With<CityCamera>, Without<LampSprite>)>,
    mut lamps: Query<(&mut Transform, &LampSprite)>,
) {
    for (mut transform, lamp) in &mut lamps {
        transform.translation = lamp.0 + (camera.translation - lamp.0).normalize_or_zero() * 0.9;
        transform.rotation = camera.rotation;
    }
}

pub fn toggle(
    config: Res<Config>,
    mut lamps: Query<&mut Visibility, (With<LampSprite>, Without<SunOrStar>, Without<Card>)>,
    mut sky: Query<&mut Visibility, (With<SunOrStar>, Without<LampSprite>, Without<Card>)>,
    mut cones: Query<&mut Visibility, (With<Card>, Without<LampSprite>, Without<SunOrStar>)>,
) {
    if config.is_changed() {
        lamps.iter_mut().for_each(|mut v| *v = visible(config.show_glows));
        sky.iter_mut().for_each(|mut v| *v = visible(config.show_sun));
        cones.iter_mut().for_each(|mut v| *v = visible(config.show_cones));
    }
}
