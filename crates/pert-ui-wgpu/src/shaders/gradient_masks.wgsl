struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) gradient_index: u32,
    @location(1) uv: vec2<f32>,
};
@group(0) @binding(0) var coverage: texture_2d<f32>;
@group(0) @binding(1) var coverage_sampler: sampler;
@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) gradient_index: u32,
    @location(2) uv: vec2<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.gradient_index = gradient_index;
    output.uv = uv;
    return output;
}
@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(coverage, coverage_sampler, input.uv).r;
    return gradient_color(input.gradient_index, input.position.xy) * alpha;
}

@fragment fn squared(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(coverage, coverage_sampler, input.uv).r;
    return gradient_color(input.gradient_index, input.position.xy) * (alpha * alpha);
}

@fragment fn text_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = clamp(textureSample(coverage, coverage_sampler, input.uv).r, 0.0, 1.0);
    let c = gradient_color(input.gradient_index, input.position.xy);
    if c.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    let rgb = clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0));
    let y = clamp(0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b, 0.0, 1.0);
    let l = select(1.055 * pow(max(y, 0.0031308), 1.0 / 2.4) - 0.055, 12.92 * y, y <= 0.0031308);
    let k = 0.45 * (1.0 - 2.0 * l);
    let adjusted = clamp(alpha + alpha * (1.0 - alpha) * k, 0.0, 1.0);
    return c * adjusted;
}
