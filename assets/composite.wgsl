// Composite shader for channel packing

struct ChannelConfig {
    channel_index: u32,
    invert: u32,
    flip_h: u32,
    flip_v: u32,
}

struct Config {
    r: ChannelConfig,
    g: ChannelConfig,
    b: ChannelConfig,
    a: ChannelConfig,
}

@group(0) @binding(0) var r_texture: texture_2d<f32>;
@group(0) @binding(1) var g_texture: texture_2d<f32>;
@group(0) @binding(2) var b_texture: texture_2d<f32>;
@group(0) @binding(3) var a_texture: texture_2d<f32>;
@group(0) @binding(4) var output_texture: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var<uniform> config: Config;

fn get_coords(coords: vec2<u32>, dims: vec2<u32>, flip_h: u32, flip_v: u32) -> vec2<u32> {
    var x = coords.x;
    var y = coords.y;

    if flip_h != 0u {
        x = dims.x - 1u - x;
    }

    if flip_v != 0u {
        y = dims.y - 1u - y;
    }

    return vec2<u32>(x, y);
}

fn get_channel_value(pixel: vec4<f32>, channel_index: u32, invert: u32) -> f32 {
    var value: f32;

    switch channel_index {
        case 0u: { value = pixel.r; }
        case 1u: { value = pixel.g; }
        case 2u: { value = pixel.b; }
        case 3u: { value = pixel.a; }
        default: { value = 0.0; }
    }

    if invert != 0u {
        value = 1.0 - value;
    }

    return value;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let dims = textureDimensions(output_texture);
    let coords = global_id.xy;

    // Early return if outside texture bounds
    if coords.x >= dims.x || coords.y >= dims.y {
        return;
    }

    // Calculate UV coordinates for sampling (handles different texture sizes)
    let uv = vec2<f32>(f32(coords.x) / f32(dims.x), f32(coords.y) / f32(dims.y));

    // Get dimensions of each input texture
    let r_dims = textureDimensions(r_texture);
    let g_dims = textureDimensions(g_texture);
    let b_dims = textureDimensions(b_texture);
    let a_dims = textureDimensions(a_texture);

    // Calculate sample coordinates for each texture
    var r_sample_coords = vec2<u32>(u32(uv.x * f32(r_dims.x)), u32(uv.y * f32(r_dims.y)));
    var g_sample_coords = vec2<u32>(u32(uv.x * f32(g_dims.x)), u32(uv.y * f32(g_dims.y)));
    var b_sample_coords = vec2<u32>(u32(uv.x * f32(b_dims.x)), u32(uv.y * f32(b_dims.y)));
    var a_sample_coords = vec2<u32>(u32(uv.x * f32(a_dims.x)), u32(uv.y * f32(a_dims.y)));

    // Apply flipping
    if config.r.flip_h != 0u { r_sample_coords.x = r_dims.x - 1u - r_sample_coords.x; }
    if config.r.flip_v != 0u { r_sample_coords.y = r_dims.y - 1u - r_sample_coords.y; }
    if config.g.flip_h != 0u { g_sample_coords.x = g_dims.x - 1u - g_sample_coords.x; }
    if config.g.flip_v != 0u { g_sample_coords.y = g_dims.y - 1u - g_sample_coords.y; }
    if config.b.flip_h != 0u { b_sample_coords.x = b_dims.x - 1u - b_sample_coords.x; }
    if config.b.flip_v != 0u { b_sample_coords.y = b_dims.y - 1u - b_sample_coords.y; }
    if config.a.flip_h != 0u { a_sample_coords.x = a_dims.x - 1u - a_sample_coords.x; }
    if config.a.flip_v != 0u { a_sample_coords.y = a_dims.y - 1u - a_sample_coords.y; }

    // Clamp to texture bounds
    r_sample_coords = clamp(r_sample_coords, vec2<u32>(0u), r_dims - vec2<u32>(1u));
    g_sample_coords = clamp(g_sample_coords, vec2<u32>(0u), g_dims - vec2<u32>(1u));
    b_sample_coords = clamp(b_sample_coords, vec2<u32>(0u), b_dims - vec2<u32>(1u));
    a_sample_coords = clamp(a_sample_coords, vec2<u32>(0u), a_dims - vec2<u32>(1u));

    // Sample textures
    let r_pixel = textureLoad(r_texture, r_sample_coords, 0);
    let g_pixel = textureLoad(g_texture, g_sample_coords, 0);
    let b_pixel = textureLoad(b_texture, b_sample_coords, 0);
    let a_pixel = textureLoad(a_texture, a_sample_coords, 0);

    // Extract and process each channel
    let r = get_channel_value(r_pixel, config.r.channel_index, config.r.invert);
    let g = get_channel_value(g_pixel, config.g.channel_index, config.g.invert);
    let b = get_channel_value(b_pixel, config.b.channel_index, config.b.invert);
    let a = get_channel_value(a_pixel, config.a.channel_index, config.a.invert);

    // Write composited result
    let output = vec4<f32>(r, g, b, a);
    textureStore(output_texture, coords, output);
}