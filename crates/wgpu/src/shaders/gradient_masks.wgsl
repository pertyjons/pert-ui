struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) gradient_index: u32,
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
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    return gradient_color(input.gradient_index, input.position.xy) * alpha;
}

@fragment fn squared(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(coverage, coverage_sampler, input.uv).r;
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    return gradient_color(input.gradient_index, input.position.xy) * (alpha * alpha);
}

@fragment fn text_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = saturate(textureSample(coverage, coverage_sampler, input.uv).r);
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    let straight = gradient_straight_color(input.gradient_index, input.position.xy);
    if straight.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    var adjusted = alpha;
    if alpha < 1.0 {
        let y = saturate(dot(saturate(straight.rgb), vec3<f32>(0.2126, 0.7152, 0.0722)));
        let l = select(
            1.055 * pow(max(y, 0.0031308), 1.0 / 2.4) - 0.055,
            12.92 * y,
            y <= 0.0031308,
        );
        let k = 0.45 * (1.0 - 2.0 * l);
        adjusted = saturate(alpha + alpha * (1.0 - alpha) * k);
    }
    return vec4<f32>(straight.rgb * straight.a, straight.a) * adjusted;
}
