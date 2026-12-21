struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) gradient_index: u32,
    @location(1) @interpolate(flat, either) offset: vec2<f32>,
};

@group(0) @binding(0) var page: texture_2d<f32>;

@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) gradient_index: u32,
    @location(2) offset: vec2<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.gradient_index = gradient_index;
    output.offset = offset;
    return output;
}

@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = vec2<i32>(input.position.xy) + vec2<i32>(input.offset);
    let coverage = textureLoad(page, texel, 0).r;
    if coverage <= 0.0 {
        return vec4<f32>(0.0);
    }
    return gradient_color(input.gradient_index, input.position.xy) * coverage;
}
