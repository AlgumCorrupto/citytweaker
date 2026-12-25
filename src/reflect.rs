//! Wet road: the city is drawn once more by a camera mirrored in the road plane, and road
//! materials blend that picture in by their texture's alpha.
use crate::config::Config;
use crate::render::CityMaterial;
use crate::session::Session;
use crate::viewer::{CityCamera, SkyCamera};
use bevy::asset::RenderAssetUsages;
use bevy::camera::{visibility::RenderLayers, CameraProjection, RenderTarget, SubCameraView};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::math::Vec3A;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::window::PrimaryWindow;

/// Road surfaces: seen by the main camera, never by the mirrored one (which fills their texture).
pub const ROAD_LAYER: usize = 3;

#[derive(Resource)]
pub struct Reflection {
    pub image: Handle<Image>,
    /// Height of the mirror plane.
    pub height: f32,
    /// Materials of road surfaces, which need the height and wetness.
    pub roads: Vec<Handle<CityMaterial>>,
    /// Set when the materials are new.
    pub dirty: bool,
}

#[derive(Component)]
pub struct MirrorCity;
#[derive(Component)]
pub struct MirrorSky;

/// A perspective whose near plane is the mirror, so nothing below the road is drawn.
#[derive(Debug, Clone)]
struct Oblique {
    perspective: PerspectiveProjection,
    /// Road plane in view space: xyz normal, w offset. Positive side is kept.
    plane: Vec4,
}

impl CameraProjection for Oblique {
    fn get_clip_from_view(&self) -> Mat4 {
        let mut m = self.perspective.get_clip_from_view();
        // Reversed depth: inside the near plane means z <= w, so z = w - k * distance to the plane.
        let z = m.row(3) - self.plane * 0.4;
        m.x_axis.z = z.x;
        m.y_axis.z = z.y;
        m.z_axis.z = z.z;
        m.w_axis.z = z.w;
        m
    }
    fn get_clip_from_view_for_sub(&self, _: &SubCameraView) -> Mat4 {
        self.get_clip_from_view()
    }
    // The aspect ratio is the window's, not that of the fixed-size texture.
    fn update(&mut self, _: f32, _: f32) {}
    fn far(&self) -> f32 {
        self.perspective.far
    }
    fn get_frustum_corners(&self, near: f32, far: f32) -> [Vec3A; 8] {
        self.perspective.get_frustum_corners(near, far)
    }
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut image = Image::new_fill(
        Extent3d { width: 960, height: 540, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Bgra8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    let handle = images.add(image);
    commands.spawn((
        Camera3d::default(),
        Camera { order: -4, is_active: false, clear_color: Color::BLACK.into(), ..default() },
        RenderTarget::Image(handle.clone().into()),
        Tonemapping::None,
        RenderLayers::layer(1),
        MirrorSky,
    ));
    commands.spawn((
        Camera3d::default(),
        Camera { order: -3, is_active: false, clear_color: ClearColorConfig::None, ..default() },
        RenderTarget::Image(handle.clone().into()),
        Projection::custom(Oblique { perspective: default(), plane: Vec4::Y }),
        Tonemapping::None,
        MirrorCity,
    ));
    commands.insert_resource(Reflection { image: handle, height: 0.0, roads: Vec::new(), dirty: false });
}

/// Height of the traffic lane nearest to `at`, seen from above.
fn road_height(lanes: &[[Vec3; 2]], at: Vec3) -> Option<f32> {
    lanes
        .iter()
        .map(|&[a, b]| {
            let (ab, ap) = ((b - a).xz(), (at - a).xz());
            let t = (ap.dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let point = a.lerp(b, t);
            // A little weight on height picks the deck we are on where roads cross.
            ((point.xz() - at.xz()).length() + (point.y - at.y).abs() * 0.3, point.y)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, y)| y)
}

#[allow(clippy::type_complexity)]
pub fn update(
    config: Res<Config>,
    session: Res<Session>,
    mut reflection: ResMut<Reflection>,
    mut materials: ResMut<Assets<CityMaterial>>,
    window: Single<&Window, With<PrimaryWindow>>,
    main: Single<(&Transform, &Projection), (With<CityCamera>, Without<MirrorCity>, Without<MirrorSky>)>,
    mut city_camera: Single<(&mut Camera, &mut Transform, &mut Projection), (With<MirrorCity>, Without<MirrorSky>)>,
    mut sky_camera: Single<(&mut Camera, &mut Transform), (With<MirrorSky>, Without<MirrorCity>)>,
    sky: Query<&Camera, (With<SkyCamera>, Without<MirrorCity>, Without<MirrorSky>)>,
) {
    let on = config.show_reflections && session.city.is_some();
    let (camera, projection) = *main;
    let mut height = reflection.height;
    if let Some(city) = &session.city {
        let ahead = camera.translation + camera.forward().reject_from(Vec3::Y).normalize_or_zero() * 15.0;
        height = road_height(&city.ai.roads, ahead).unwrap_or(0.0);
    }
    if reflection.dirty || config.is_changed() || (height - reflection.height).abs() > 0.05 {
        reflection.height = height;
        reflection.dirty = false;
        let wet = if on { config.wetness } else { 0.0 };
        for handle in &reflection.roads {
            if let Some(mut material) = materials.get_mut(handle) {
                material.set_mirror(height, wet);
            }
        }
    }

    let (mirror_city, mirror_transform, mirror_projection) = &mut *city_camera;
    let (mirror_sky, sky_transform) = &mut *sky_camera;
    // Under the plane there is nothing to reflect.
    let active = on && camera.translation.y > reflection.height + 0.1;
    if mirror_city.is_active != active {
        mirror_city.is_active = active;
        mirror_sky.is_active = active;
    }
    if !active {
        return;
    }
    if let Some(sky) = sky.iter().next() {
        mirror_sky.clear_color = sky.clear_color;
    }
    // Mirroring alone would turn the camera inside out, so "up" is flipped back. The picture is
    // then upside down, which the road shader undoes.
    let flip = |v: Vec3| Vec3::new(v.x, -v.y, v.z);
    let mut eye = camera.translation;
    eye.y = 2.0 * reflection.height - eye.y;
    let rotation = Transform::default().looking_to(flip(*camera.forward()), -flip(*camera.up())).rotation;
    **mirror_transform = Transform::from_translation(eye).with_rotation(rotation);
    **sky_transform = Transform::from_rotation(rotation);
    let Projection::Perspective(main_perspective) = projection else { return };
    let mut perspective = main_perspective.clone();
    perspective.aspect_ratio = window.width() / window.height().max(1.0);
    let normal = rotation.inverse() * Vec3::Y;
    let plane = normal.extend(eye.y - (reflection.height + 0.05));
    **mirror_projection = Projection::custom(Oblique { perspective, plane });
}
