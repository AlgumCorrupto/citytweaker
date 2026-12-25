//! The model popup's 3D view: a second camera rendering one model into a texture.
use crate::session::Session;
use crate::viewer::GeomAssets;
use bevy::asset::RenderAssetUsages;
use bevy::camera::{visibility::RenderLayers, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy_egui::{egui, EguiTextureHandle, EguiUserTextures};

const LAYER: usize = 2;
pub const SIZE: u32 = 768;

#[derive(Resource)]
pub struct PreviewTarget(pub egui::TextureId);

#[derive(Component)]
pub struct PreviewCamera;
#[derive(Component)]
pub struct PreviewEntity;

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut egui_textures: ResMut<EguiUserTextures>) {
    let mut image = Image::new_fill(
        Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Bgra8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    let handle = images.add(image);
    commands.insert_resource(PreviewTarget(egui_textures.add_image(EguiTextureHandle::Strong(handle.clone()))));
    commands.spawn((
        Camera3d::default(),
        Camera { order: -2, is_active: false, clear_color: Color::srgb(0.13, 0.13, 0.15).into(), ..default() },
        RenderTarget::Image(handle.into()),
        Tonemapping::None,
        RenderLayers::layer(LAYER),
        PreviewCamera,
    ));
}

pub fn update(
    mut commands: Commands,
    session: Res<Session>,
    assets: Res<GeomAssets>,
    old: Query<Entity, With<PreviewEntity>>,
    mut camera: Single<(&mut Camera, &mut Transform), With<PreviewCamera>>,
    // (model, city generation) currently shown.
    mut shown: Local<Option<(usize, u32)>>,
) {
    let wanted = session.model_view.map(|g| (g, session.generation));
    let (camera, transform) = &mut *camera;
    if camera.is_active != wanted.is_some() {
        camera.is_active = wanted.is_some();
    }
    if *shown != wanted {
        *shown = wanted;
        for e in &old {
            commands.entity(e).despawn();
        }
        if let Some((geom, _)) = wanted {
            for (mesh, material) in assets.0.get(geom).into_iter().flatten() {
                commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::default(), RenderLayers::layer(LAYER), PreviewEntity));
            }
        }
    }
    let Some((geom, _)) = wanted else { return };
    let Some(g) = session.city.as_ref().and_then(|c| c.geoms.get(geom)) else { return };
    let centre = (g.min + g.max) * 0.5;
    let radius = ((g.max - g.min).length() * 0.5).max(0.1);
    let orbit = &session.orbit;
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, orbit.pitch, 0.0);
    // 2.8 radii fits the whole bounding sphere in the default field of view.
    **transform = Transform::from_translation(centre + rotation * Vec3::Z * radius * 2.8 * orbit.zoom).with_rotation(rotation);
}
