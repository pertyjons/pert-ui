struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) premul_tint: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

// The sRGB texture format decodes texels to linear light before filtering, and
// they are already premultiplied, so the straight-alpha tint is premultiplied
// once per vertex.
@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.premul_tint = vec4<f32>(tint.rgb * tint.a, tint.a);
    output.uv = uv;
    return output;
}

// Sample explicitly at the view's base mip level (0.0) so multi-mip external
// host textures never drift into stale or unpopulated lower mips and match
// `pert-ui-cpu`'s single-level snapshot sampling.
@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(image, image_sampler, input.uv, 0.0) * input.premul_tint;
}

// For opaque external textures, ignore the source alpha channel (treating it
// as 1.0) before multiplying by the premultiplied tint.
@fragment fn fragment_opaque(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(image, image_sampler, input.uv, 0.0);
    return vec4<f32>(texel.rgb, 1.0) * input.premul_tint;
}
