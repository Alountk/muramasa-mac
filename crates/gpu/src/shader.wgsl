// A prepared scene's triangles: positions are pixels of the game's 960 x 544 picture (y down), the colour already
// carries the draw's tint, and the texture (a white 1 x 1 one for draws that do not sample) is read by the sampler its texture asks for (nearest texel or bilinear).
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) colour: vec4<f32>,
};

@vertex
fn vs(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) colour: vec4<f32>,
) -> Out {
    var out: Out;
    out.position = vec4<f32>(position.x / 960.0 * 2.0 - 1.0, 1.0 - position.y / 544.0 * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.colour = colour;
    return out;
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureSampleLevel(image, nearest, in.uv, 0.0) * in.colour;
}
