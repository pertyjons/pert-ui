struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

struct TextVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) color: vec4<f32>,
    // Pack constant contrast factor `k` with `uv` to keep two output
    // locations (matching `VertexOutput` and avoiding URB-size transitions
    // between pipelines on Intel GPUs).
    @location(1) uv_k: vec3<f32>,
};

@group(0) @binding(0) var coverage: texture_2d<f32>;
@group(0) @binding(1) var coverage_sampler: sampler;

@vertex fn vertex(
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.color = color;
    output.uv = uv;
    return output;
}

// Foreground luminance and its contrast factor are constant across a solid
// text quad, so compute them once per vertex instead of per fragment.
@vertex fn text_vertex(
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
) -> TextVertexOutput {
    let y = saturate(dot(color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)));
    let l = select(
        1.055 * pow(max(y, 0.0031308), 1.0 / 2.4) - 0.055,
        12.92 * y,
        y <= 0.0031308,
    );
    let k = 0.45 * (1.0 - 2.0 * l);
    var output: TextVertexOutput;
    output.position = vec4<f32>(position, 0.0, 1.0);
    output.color = color;
    output.uv_k = vec3<f32>(uv, k);
    return output;
}

@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(coverage, coverage_sampler, input.uv).r;
    return vec4<f32>(input.color.rgb, input.color.a * alpha);
}

@fragment fn squared(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(coverage, coverage_sampler, input.uv).r;
    return vec4<f32>(input.color.rgb, input.color.a * (alpha * alpha));
}

@fragment fn text_fragment(input: TextVertexOutput) -> @location(0) vec4<f32> {
    let alpha = saturate(textureSample(coverage, coverage_sampler, input.uv_k.xy).r);
    let adjusted = saturate(alpha + alpha * (1.0 - alpha) * input.uv_k.z);
    return vec4<f32>(input.color.rgb, input.color.a * adjusted);
}
