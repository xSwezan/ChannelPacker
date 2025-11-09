// Preview shader for individual channel display

struct PreviewConfig {
    channel_index: u32,
    invert: u32,
    flip_h: u32,
    flip_v: u32,
}

@group(0) @binding(0) var input_texture: texture_2d<f32>;
@group(0) @binding(1) var output_texture: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> config: PreviewConfig;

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

    // Get transformed coordinates
    let input_dims = textureDimensions(input_texture);
    let transformed_coords = get_coords(coords, input_dims, config.flip_h, config.flip_v);

    // Sample input texture
    let pixel = textureLoad(input_texture, transformed_coords, 0);

    // Extract the specified channel
    let channel_value = get_channel_value(pixel, config.channel_index, config.invert);

    // Output as colored channel (e.g., red channel shows as red)
    var output: vec4<f32>;
    switch config.channel_index {
        case 0u: { output = vec4<f32>(channel_value, 0.0, 0.0, 1.0); }
        case 1u: { output = vec4<f32>(0.0, channel_value, 0.0, 1.0); }
        case 2u: { output = vec4<f32>(0.0, 0.0, channel_value, 1.0); }
        case 3u: { output = vec4<f32>(channel_value, channel_value, channel_value, 1.0); }
        default: { output = vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    }

    textureStore(output_texture, coords, output);
}