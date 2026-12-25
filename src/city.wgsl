#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::{globals, view}

struct Params {
    tint: vec4<f32>,
    detail_scale: vec2<f32>,
    cutoff: f32,
    flags: u32,
    ambient: vec4<f32>,
    light_direction: array<vec4<f32>, 3>,
    light_colour: array<vec4<f32>, 3>,
    mirror: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: Params;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var base_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var base_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var detail_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var detail_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var reflection_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var reflection_sampler: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var uv = in.uv;
    // Water drifts. The speed is chosen by eye: the .pck does not seem to hold one.
    if (params.flags & 128u) != 0u { uv += globals.time * vec2<f32>(0.02, 0.012); }
    let texel = textureSample(base_texture, base_sampler, uv);
    let detail = textureSample(detail_texture, detail_sampler, in.uv * params.detail_scale);
    let face = normalize(cross(dpdx(in.world_position.xyz), dpdy(in.world_position.xyz)));

    var alpha = texel.a;
    if (params.flags & 16u) != 0u { alpha = 1.0 - alpha; }
    if alpha < params.cutoff { discard; }

    // The game multiplies in gamma space, so do the same and linearize at the end.
    var colour = params.tint.rgb;
    let textured = (params.flags & 1u) != 0u;
    let coloured = (params.flags & 2u) != 0u;
    if textured {
        colour *= texel.rgb;
        if (params.flags & 8u) != 0u { colour *= 1.0 - detail.a; }
    }
    if coloured { colour *= in.color.rgb; }
    if (params.flags & 64u) != 0u {
        // Flat normal of the side being looked at.
        var normal = face;
        if dot(normal, view.world_position - in.world_position.xyz) < 0.0 { normal = -normal; }
        var light = params.ambient.rgb;
        for (var i = 0; i < 3; i++) {
            light += params.light_colour[i].rgb * max(dot(normal, -params.light_direction[i].xyz), 0.0);
        }
        colour *= light;
    }
    // With both off everything would be flat white: shade by face direction.
    if !textured && !coloured { colour *= 0.35 + 0.65 * abs(dot(face, normalize(vec3<f32>(0.4, 0.8, 0.3)))); }

    let keep_alpha = (params.flags & 32u) != 0u;
    // Bevy blends additive materials as premultiplied alpha: alpha 0 means "add".
    if (params.flags & 512u) != 0u { return vec4<f32>(to_linear(colour) * alpha, 0.0); }
    var linear = to_linear(colour);
    // Wet road. The square viewport is the model popup, which has no reflection.
    let wet = params.mirror.y;
    if (params.flags & 256u) != 0u && wet > 0.0 && view.viewport.z != view.viewport.w && abs(face.y) > 0.9 {
        let level = 1.0 - smoothstep(0.5, 1.5, abs(in.world_position.y - params.mirror.x));
        // The road texture's alpha is its share of reflection, the detail pass its roughness.
        let share = clamp(texel.a * 5.0, 0.0, 1.0);
        let gloss = clamp(1.0 - detail.a * 1.6 + texel.a * 1.5, 0.0, 1.0);
        let to_eye = normalize(view.world_position - in.world_position.xyz);
        let fresnel = 0.04 + 0.96 * pow(1.0 - clamp(abs(to_eye.y), 0.0, 1.0), 5.0);
        linear = to_linear(colour * mix(1.0, 0.55, wet * level));
        // Upside down in the texture, see reflect.rs. Rough road smears it, mostly downwards.
        let screen = (in.position.xy - view.viewport.xy) / view.viewport.zw;
        let at = vec2<f32>(screen.x, 1.0 - screen.y);
        let radius = 0.002 + (1.0 - gloss) * 0.014;
        var mirrored = vec3<f32>(0.0);
        for (var x = -1; x <= 1; x++) {
            for (var y = -2; y <= 2; y++) {
                let offset = vec2<f32>(f32(x) * radius * 0.5, f32(y) * radius * 1.2);
                mirrored += textureSampleLevel(reflection_texture, reflection_sampler, at + offset, 0.0).rgb;
            }
        }
        linear = mix(linear, mirrored / 15.0, clamp(share * (0.35 + 0.65 * fresnel) * wet * level, 0.0, 1.0));
    }
    return vec4<f32>(linear, select(1.0, alpha, keep_alpha));
}
