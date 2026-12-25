//! Cameras, scene spawning, fly controls and picking.
use crate::city::Part;
use crate::config::Config;
use crate::effects;
use crate::reflect;
use crate::render::{self, CityMaterial};
use crate::session::Session;
use bevy::asset::RenderAssetUsages;
use bevy::camera::{visibility::RenderLayers, ClearColorConfig};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_egui::{EguiGlobalSettings, PrimaryEguiContext};
use std::collections::{HashMap, HashSet};

#[derive(Component)]
pub struct CityCamera;
#[derive(Component)]
pub struct SkyCamera;
#[derive(Component)]
pub struct CityEntity;
#[derive(Component)]
pub struct Garage;

/// GPU handles of every model, shared with the model popup.
#[derive(Resource, Default)]
pub struct GeomAssets(pub Vec<Vec<(Handle<Mesh>, Handle<CityMaterial>)>>);

#[derive(Component, Default)]
pub struct FlyCam {
    yaw: f32,
    pitch: f32,
}

pub fn setup(mut commands: Commands, mut egui: ResMut<EguiGlobalSettings>) {
    egui.auto_create_primary_context = false;
    // Sky pass: its own layer, drawn first, never moves.
    commands.spawn((
        Camera3d::default(),
        Camera { order: -1, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
        Tonemapping::None,
        RenderLayers::layer(1),
        SkyCamera,
    ));
    // City pass: keeps the sky colour, clears only depth.
    commands.spawn((
        Camera3d::default(),
        Camera { order: 0, clear_color: ClearColorConfig::None, ..default() },
        Projection::from(PerspectiveProjection { far: 30000.0, ..default() }),
        Tonemapping::None,
        Transform::from_xyz(0.0, 80.0, 0.0),
        FlyCam::default(),
        CityCamera,
        RenderLayers::from_layers(&[0, reflect::ROAD_LAYER]),
        PrimaryEguiContext,
    ));
}

fn mesh(part: &Part) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, part.pos.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, part.uv.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, part.col.clone())
        .with_inserted_indices(Indices::U32(part.idx.clone()))
}

/// Reflection maps are mostly near zero; a solid alpha means the texture has none.
fn low_alpha(rgba: &[u8]) -> bool {
    let sum: usize = rgba.chunks_exact(4).map(|p| p[3] as usize).sum();
    sum < rgba.len() / 4 * 128
}

pub fn spawn_city(
    mut commands: Commands,
    mut session: ResMut<Session>,
    config: Res<Config>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<CityMaterial>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    old: Query<Entity, With<CityEntity>>,
    mut camera: Single<(&mut Transform, &mut FlyCam), With<CityCamera>>,
    mut sky_camera: Single<&mut Camera, With<SkyCamera>>,
    mut assets: ResMut<GeomAssets>,
    mut reflection: ResMut<reflect::Reflection>,
) {
    if !session.spawn_pending {
        return;
    }
    session.spawn_pending = false;
    session.generation += 1;
    let reframe = std::mem::take(&mut session.reframe);
    assets.0.clear();
    for e in &old {
        commands.entity(e).despawn();
    }
    let Some(city) = &session.city else { return };

    let handles: Vec<Handle<Image>> = city.textures.iter().map(|t| images.add(render::image(t))).collect();
    let mut cache = HashMap::new();
    reflection.roads.clear();
    reflection.dirty = true;
    let mirror = reflection.image.clone();
    let roads = &mut reflection.roads;
    let mut road_materials = HashSet::new();
    let mut make = |part: &Part| {
        let material = cache
            .entry(part.mat.clone())
            .or_insert_with(|| {
                let mut m = CityMaterial::new(&part.mat, &handles);
                m.set_toggles(&config, city.lighting.as_ref());
                if let Some(a) = part.mat.anim {
                    m.set_animation(&city.animations[a], &handles);
                }
                // A road: a textured ground surface whose alpha is low, i.e. a reflection map.
                let road = part.mat.role == "ground"
                    && part.mat.detail.is_some()
                    && part.mat.tex.is_some_and(|t| low_alpha(&city.textures[t].rgba));
                if road {
                    m.set_reflection(mirror.clone());
                }
                let handle = materials.add(m);
                if road {
                    roads.push(handle.clone());
                    road_materials.insert(handle.id());
                }
                handle
            })
            .clone();
        (meshes.add(mesh(part)), material)
    };

    let geoms: Vec<Vec<_>> = city.geoms.iter().map(|g| g.parts.iter().filter(|p| !p.idx.is_empty()).map(&mut make).collect()).collect();
    let mut centre = Vec3::ZERO;
    for object in &city.objects {
        let g = &city.geoms[object.geom];
        centre += object.transform.transform_point3((g.min + g.max) * 0.5);
        for (mesh, material) in &geoms[object.geom] {
            let mut entity = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::from_matrix(object.transform), CityEntity));
            if road_materials.contains(&material.id()) {
                entity.insert(RenderLayers::layer(reflect::ROAD_LAYER));
            }
            // The game's light cones are flat cards that turn to face the viewer.
            if g.name.contains("light_card") && !g.name.ends_with("locator1") {
                entity.insert((effects::Card(Transform::from_matrix(object.transform)), effects::cone_visibility(config.show_cones)));
            }
            // The game turns this one from code, so the .pck holds no speed for it.
            if g.name.starts_with("a_prop_anim_cokesign") {
                entity.insert(Spin);
            }
            if object.garage {
                entity.insert((Garage, garage_visibility(config.show_garage)));
            }
        }
    }
    // Each sky panel has its own texture: tiling would blend in the opposite edge and show seams.
    let mut sky_handles = handles.clone();
    for id in city.sky.iter().filter_map(|p| p.mat.tex).collect::<HashSet<_>>() {
        sky_handles[id] = images.add(render::clamped_image(&city.textures[id]));
    }
    for part in &city.sky {
        let material = materials.add({
            let mut m = CityMaterial::new(&part.mat, &sky_handles);
            m.set_toggles(&config, city.lighting.as_ref());
            m
        });
        let mesh = meshes.add(mesh(part));
        commands.spawn((Mesh3d(mesh), MeshMaterial3d(material), Transform::default(), RenderLayers::layer(1), CityEntity));
    }

    // Just inside the nearest point of the sky dome.
    let nearest = city.sky.iter().flat_map(|p| &p.pos).map(|p| Vec3::from_array(*p).length()).filter(|d| *d > 1.0).fold(f32::MAX, f32::min);
    let sky_radius = if nearest < f32::MAX { nearest * 0.9 } else { 1000.0 };
    effects::spawn(&mut commands, &mut meshes, &mut plain, &mut images, city, &config, sky_radius);
    assets.0 = geoms;
    if reframe {
        centre /= city.objects.len().max(1) as f32;
        let (transform, fly) = &mut *camera;
        transform.translation = Vec3::new(centre.x, 80.0, centre.z);
        fly.yaw = 0.0;
        fly.pitch = -0.2;
        transform.rotation = Quat::from_euler(EulerRot::YXZ, fly.yaw, fly.pitch, 0.0);
    }
    sky_camera.clear_color = ClearColorConfig::Custom(Color::srgb(city.clear[0], city.clear[1], city.clear[2]));
}

fn garage_visibility(show: bool) -> Visibility {
    if show { Visibility::Inherited } else { Visibility::Hidden }
}

pub fn apply_toggles(config: Res<Config>, session: Res<Session>, mut materials: ResMut<Assets<CityMaterial>>, mut garage: Query<&mut Visibility, With<Garage>>) {
    if !config.is_changed() {
        return;
    }
    let lighting = session.city.as_ref().and_then(|c| c.lighting.as_ref());
    for (_, m) in materials.iter_mut() {
        m.set_toggles(&config, lighting);
    }
}

pub fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut session: ResMut<Session>,
    mut config: ResMut<Config>,
    mut camera: Single<(&mut Transform, &mut FlyCam), With<CityCamera>>,
    mut sky: Single<&mut Transform, (With<SkyCamera>, Without<CityCamera>)>,
    mut window: Single<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    // While rotating or panning: where the cursor was when the drag began.
    mut drag: Local<Option<Option<Vec2>>>,
) {
    let (transform, fly) = &mut *camera;
    // "Go to" from the asset browser: stand off the object and look at it.
    if let Some(i) = session.go_to.take() {
        if let Some((object, geom)) = session.city.as_ref().and_then(|c| c.objects.get(i).map(|o| (o, &c.geoms[o.geom]))) {
            let target = object.transform.transform_point3((geom.min + geom.max) * 0.5);
            let distance = (geom.max - geom.min).length().max(6.0);
            let back = Quat::from_euler(EulerRot::YXZ, fly.yaw, -0.35, 0.0) * Vec3::Z;
            fly.pitch = -0.35;
            transform.translation = target + back * distance;
            transform.rotation = Quat::from_euler(EulerRot::YXZ, fly.yaw, fly.pitch, 0.0);
        }
    }

    // A drag that starts on the viewport keeps going even if it crosses a window.
    let (window, cursor) = &mut *window;
    if buttons.just_pressed(MouseButton::Right) && !session.ui_has_pointer {
        *drag = Some(window.cursor_position());
        // Bevy falls back to "confined" where the platform cannot lock.
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if drag.is_some() && !buttons.pressed(MouseButton::Right) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
        // Put the pointer back where it was.
        if let Some(Some(position)) = drag.take() {
            window.set_cursor_position(Some(position));
        }
    }
    if drag.is_some() {
        let d = motion.delta;
        if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
            let pan = transform.right() * -d.x + transform.up() * d.y;
            transform.translation += pan * config.move_speed * 0.004;
        } else {
            fly.yaw -= d.x * config.mouse_sensitivity;
            fly.pitch = (fly.pitch - d.y * config.mouse_sensitivity).clamp(-1.55, 1.55);
            transform.rotation = Quat::from_euler(EulerRot::YXZ, fly.yaw, fly.pitch, 0.0);
        }
    }
    if !session.ui_has_keyboard {
        let axis = |plus: KeyCode, minus: KeyCode| (keys.pressed(plus) as i32 - keys.pressed(minus) as i32) as f32;
        let direction = transform.forward() * axis(KeyCode::KeyW, KeyCode::KeyS)
            + transform.right() * axis(KeyCode::KeyD, KeyCode::KeyA)
            + Vec3::Y * axis(KeyCode::KeyE, KeyCode::KeyQ);
        let boost = if keys.pressed(KeyCode::ShiftLeft) { 5.0 } else { 1.0 };
        transform.translation += direction.normalize_or_zero() * config.move_speed * boost * time.delta_secs();
    }
    if !session.ui_has_pointer && scroll.delta.y != 0.0 {
        config.move_speed = (config.move_speed * 1.15f32.powf(scroll.delta.y.signum())).clamp(2.0, 1000.0);
    }
    sky.rotation = transform.rotation;
}

/// Ray against one triangle, returns the distance.
fn hit(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    let t = e2.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
}

pub fn pick(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
    mut session: ResMut<Session>,
    config: Res<Config>,
) {
    // Not while the right button is rotating the camera.
    if session.ui_has_pointer || !buttons.just_pressed(MouseButton::Left) || buttons.pressed(MouseButton::Right) {
        return;
    }
    // A click that hits nothing closes the piece menu.
    session.menu_at = None;
    let Some(cursor) = window.cursor_position() else { return };
    let Ok(ray) = camera.0.viewport_to_world(camera.1, cursor) else { return };

    let mut best: Option<(f32, usize)> = None;
    if let Some(city) = &session.city {
        for (i, object) in city.objects.iter().enumerate() {
            if object.garage && !config.show_garage {
                continue;
            }
            let inverse = object.transform.inverse();
            // Not normalized, so distances stay in world units.
            let origin = inverse.transform_point3(ray.origin);
            let dir = inverse.transform_vector3(*ray.direction);
            let g = &city.geoms[object.geom];
            let (t0, t1) = ((g.min - 0.01 - origin) / dir, (g.max + 0.01 - origin) / dir);
            let near = t0.min(t1).max_element();
            let far = t0.max(t1).min_element();
            if far < near.max(0.0) || best.is_some_and(|(t, _)| near > t) {
                continue;
            }
            for part in &g.parts {
                for f in part.idx.chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(part.pos[f[k] as usize]));
                    if let Some(t) = hit(origin, dir, a, b, c) {
                        if best.is_none_or(|(old, _)| t < old) {
                            best = Some((t, i));
                        }
                    }
                }
            }
        }
    }
    session.selected = best.map(|(_, i)| i);
    session.menu_at = best.map(|_| cursor);
    session.show_textures &= best.is_some();
}

/// A system of its own: `Gizmos` already reads the store, so one system cannot also write it.
pub fn line_depth(config: Res<Config>, mut store: ResMut<GizmoConfigStore>) {
    if config.is_changed() {
        let (settings, _) = store.config_mut::<DefaultGizmoConfigGroup>();
        settings.depth_bias = if config.lines_on_top { -1.0 } else { 0.0 };
    }
}

/// Arrows show which way traffic and trains go.
pub fn draw_ai(mut gizmos: Gizmos, session: Res<Session>, config: Res<Config>) {
    let Some(city) = &session.city else { return };
    // Just above the ground, so the road surface does not hide them.
    let lift = Vec3::Y * 0.4;
    for (on, lines, colour) in [
        (config.show_roads, &city.ai.roads, Color::srgb(0.0, 0.9, 1.0)),
        (config.show_trains, &city.ai.trains, Color::srgb(1.0, 0.5, 0.0)),
    ] {
        for &[a, b] in lines.iter().filter(|_| on) {
            let (a, b) = (a + lift, b + lift);
            gizmos.line(a, b, colour);
            let length = a.distance(b);
            let forward = (b - a).normalize_or_zero();
            let side = forward.cross(Vec3::Y).normalize_or_zero();
            // One arrow about every 20 m, at least one per segment.
            let count = (length / 20.0).round().max(1.0);
            let size = (length * 0.3).min(1.5);
            for i in 0..count as usize {
                let tip = a + forward * (length * (i as f32 + 0.5) / count + size * 0.5);
                gizmos.line(tip, tip - (forward - side * 0.7) * size, colour);
                gizmos.line(tip, tip - (forward + side * 0.7) * size, colour);
            }
        }
    }
    for &[a, b] in city.ai.peds.iter().filter(|_| config.show_peds) {
        gizmos.line(a + lift, b + lift, Color::srgb(1.0, 0.2, 0.9));
    }
}

pub fn animate(time: Res<Time>, mut materials: ResMut<Assets<CityMaterial>>) {
    // Only materials whose frame changed are touched, as each change re-uploads it.
    let seconds = time.elapsed_secs_f64();
    let due: Vec<_> = materials.iter().filter_map(|(id, m)| Some((id, m.due_frame(seconds)?))).collect();
    for (id, frame) in due {
        if let Some(m) = materials.get_mut(id) {
            m.show_frame(frame);
        }
    }
}

/// A model that turns about its own vertical axis.
#[derive(Component)]
pub struct Spin;

/// Radians per second: one turn every four seconds, chosen by eye.
const SPIN_SPEED: f32 = std::f32::consts::FRAC_PI_2;

pub fn spin(time: Res<Time>, mut spinning: Query<&mut Transform, With<Spin>>) {
    for mut transform in &mut spinning {
        transform.rotate_y(SPIN_SPEED * time.delta_secs());
    }
}
