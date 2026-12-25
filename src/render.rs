use crate::city::{Animation, Blend, Lighting, MatDesc, MAX_LIGHTS};
use crate::config::Config;
use crate::texture::Texture;
use bevy::asset::{embedded_asset, RenderAssetUsages};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

pub struct CityRenderPlugin;

impl Plugin for CityRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "city.wgsl");
        app.add_plugins(MaterialPlugin::<CityMaterial>::default());
    }
}

const TEXTURES: u32 = 1;
const VERTEX_COLOURS: u32 = 2;
const LIT: u32 = 64;
const SCROLL: u32 = 128;
const REFLECT: u32 = 256;
const ADDITIVE: u32 = 512;

#[derive(ShaderType, Clone, Copy)]
pub struct Params {
    tint: Vec4,
    detail_scale: Vec2,
    cutoff: f32,
    flags: u32,
    ambient: Vec4,
    light_direction: [Vec4; MAX_LIGHTS],
    light_colour: [Vec4; MAX_LIGHTS],
    /// Height of the mirror plane, wetness.
    mirror: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct CityMaterial {
    #[uniform(0)]
    params: Params,
    #[texture(1)]
    #[sampler(2)]
    texture: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    detail: Option<Handle<Image>>,
    /// The mirrored view; road materials only.
    #[texture(5)]
    #[sampler(6)]
    reflection: Option<Handle<Image>>,
    blend: Blend,
    role: &'static str,
    /// Flip-book frames and their rate.
    frames: Vec<Handle<Image>>,
    fps: f32,
}

impl CityMaterial {
    pub fn new(desc: &MatDesc, images: &[Handle<Image>]) -> Self {
        let mut flags = 0;
        if desc.scroll {
            flags |= SCROLL;
        }
        let mut detail_scale = Vec2::ONE;
        if let Some((_, su, sv)) = desc.detail {
            flags |= 8;
            detail_scale = Vec2::new(f32::from_bits(su), f32::from_bits(sv));
        }
        if desc.invert_alpha {
            flags |= 16;
        }
        if matches!(desc.blend, Blend::Alpha | Blend::Add) {
            flags |= 32;
        }
        if desc.blend == Blend::Add {
            flags |= ADDITIVE;
        }
        let tint = Vec3::from_array(desc.tint.map(|c| c as f32 / 255.0));
        Self {
            params: Params {
                tint: tint.extend(1.0),
                detail_scale,
                cutoff: if desc.blend == Blend::Cutout { 0.5 } else { 0.0 },
                flags,
                ambient: Vec4::ZERO,
                light_direction: [Vec4::ZERO; MAX_LIGHTS],
                light_colour: [Vec4::ZERO; MAX_LIGHTS],
                mirror: Vec4::ZERO,
            },
            texture: desc.tex.map(|i| images[i].clone()),
            detail: desc.detail.map(|d| images[d.0].clone()),
            reflection: None,
            blend: desc.blend,
            role: desc.role,
            frames: Vec::new(),
            fps: 0.0,
        }
    }

    pub fn set_reflection(&mut self, image: Handle<Image>) {
        self.params.flags |= REFLECT;
        self.reflection = Some(image);
    }

    pub fn set_mirror(&mut self, height: f32, wetness: f32) {
        self.params.mirror = Vec4::new(height, wetness, 0.0, 0.0);
    }

    pub fn set_animation(&mut self, animation: &Animation, images: &[Handle<Image>]) {
        self.frames = animation.frames.iter().map(|&i| images[i].clone()).collect();
        self.fps = animation.fps;
    }

    /// The frame to switch to at `seconds`, if it is not the one shown.
    pub fn due_frame(&self, seconds: f64) -> Option<Handle<Image>> {
        if self.frames.is_empty() {
            return None;
        }
        let frame = &self.frames[(seconds * self.fps as f64) as usize % self.frames.len()];
        (self.texture.as_ref() != Some(frame)).then(|| frame.clone())
    }

    pub fn show_frame(&mut self, frame: Handle<Image>) {
        self.texture = Some(frame);
    }

    pub fn set_toggles(&mut self, config: &Config, lighting: Option<&Lighting>) {
        let (textures, vertex_colours) = (config.show_textures, config.show_vertex_colors);
        self.params.flags &= !(TEXTURES | VERTEX_COLOURS | LIT);
        // Things that give off their own light are left alone.
        let glows = self.blend == Blend::Add
            || matches!(self.role, "sky" | "window interior" | "reflection")
            || (self.role == "night glow" && self.blend != Blend::Opaque);
        let wanted = if self.role == "prop" { config.light_props } else { config.light_city };
        if let Some(l) = lighting.filter(|_| wanted && !glows) {
            self.params.flags |= LIT;
            self.params.ambient = l.ambient.extend(0.0);
            self.params.light_direction = [Vec4::ZERO; MAX_LIGHTS];
            self.params.light_colour = [Vec4::ZERO; MAX_LIGHTS];
            for (i, (colour, direction)) in l.directional.iter().take(MAX_LIGHTS).enumerate() {
                self.params.light_colour[i] = colour.extend(0.0);
                self.params.light_direction[i] = direction.extend(0.0);
            }
        }
        if textures {
            self.params.flags |= TEXTURES;
        }
        if vertex_colours {
            self.params.flags |= VERTEX_COLOURS;
        }
    }
}

impl Material for CityMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://citytweaker/city.wgsl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.blend {
            Blend::Opaque => AlphaMode::Opaque,
            Blend::Cutout => AlphaMode::Mask(0.5),
            Blend::Alpha => AlphaMode::Blend,
            Blend::Add => AlphaMode::Add,
        }
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Like `image`, but the edges do not wrap around.
pub fn clamped_image(t: &Texture) -> Image {
    let mut out = image(t);
    out.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        ..ImageSamplerDescriptor::linear()
    });
    out
}

/// GPU image with a box-filtered mip chain.
pub fn image(t: &Texture) -> Image {
    let mut image = Image::new(
        Extent3d { width: t.w as u32, height: t.h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        t.rgba.clone(),
        // Not sRGB: the shader does the gamma-space math itself.
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    let (mut data, mut level, mut w, mut h, mut levels) = (t.rgba.clone(), t.rgba.clone(), t.w, t.h, 1);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = Vec::with_capacity(nw * nh * 4);
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| level[((y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)) * 4 + c] as u32;
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
                }
            }
        }
        data.extend_from_slice(&next);
        (level, w, h) = (next, nw, nh);
        levels += 1;
    }
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}
