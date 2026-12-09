// Isolated layer composite pipeline: instanced quad per composited child layer.
// Reads 96-byte `LayerRecord`s from group 0 and the child depth's sRGB atlas
// page texture from group 1, multiplying the linear-light premultiplied layer
// pixel by uniform opacity and (when present) the analytic shaped clip
// coverage from `PreparedShape`'s outer boundary.
struct LayerRecord {
    // Child layer span in parent attachment NDC: left, top, right, bottom.
    ndc: vec4<f32>,
    // PreparedShape span origin in parent physical pixels (x, y), uniform
    // opacity (z), and has_clip flag (w: 1.0 when clipped, 0.0 otherwise).
    origin_opacity: vec4<f32>,
    // Integer pixel shift from parent physical pixels to child atlas texels:
    // [(ax_c - x0_c) - shift_p.x, (ay_c - y0_c) - shift_p.y, 0, 0].
    atlas_shift: vec4<f32>,
    // PreparedShape outer edges relative to span origin: left, top, right, bottom.
    edges: vec4<f32>,
    // PreparedShape outer corner sizes clockwise from top-left.
    corners: vec4<f32>,
    // Packed corner kinds (2 bits each: 0 square, 1 round, 2 cut); unused x3.
    flags: vec4<u32>,
};

@group(0) @binding(0) var<storage, read> layer_records: array<LayerRecord>;
@group(1) @binding(0) var atlas_page: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) record: u32,
};

@vertex fn vertex(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) record: u32,
) -> VertexOutput {
    let ndc = layer_records[record].ndc;
    let right = vertex == 2u || vertex == 3u || vertex == 5u;
    let bottom = vertex == 1u || vertex == 4u || vertex == 5u;
    var output: VertexOutput;
    output.position = vec4<f32>(
        select(ndc.x, ndc.z, right),
        select(ndc.y, ndc.w, bottom),
        0.0,
        1.0,
    );
    output.record = record;
    return output;
}

const SQRT_2: f32 = 1.4142135623730951;

fn ramp(distance: f32) -> f32 {
    return clamp(0.5 - distance, 0.0, 1.0);
}

fn span_len(x: f32, y: f32) -> f32 {
    if x == 0.0 {
        return abs(y);
    }
    if y == 0.0 {
        return abs(x);
    }
    return sqrt(x * x + y * y);
}

fn boundary(p: vec2<f32>, edges: vec4<f32>, sizes: vec4<f32>, kinds: u32) -> f32 {
    let qx = max(edges.x - p.x, p.x - edges.z);
    let qy = max(edges.y - p.y, p.y - edges.w);
    var distance = min(max(qx, qy), 0.0) + span_len(max(qx, 0.0), max(qy, 0.0));
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let size = sizes[corner];
        if size <= 0.0 {
            continue;
        }
        let east = corner == 1u || corner == 2u;
        let south = corner >= 2u;
        let ix = select(p.x - edges.x, -(p.x - edges.z), east);
        let iy = select(p.y - edges.y, -(p.y - edges.w), south);
        let kind = (kinds >> (2u * corner)) & 3u;
        if kind == 1u {
            if ix < size && iy < size {
                distance = max(distance, span_len(ix - size, iy - size) - size);
            }
        } else if kind == 2u {
            distance = max(distance, (size - ix - iy) / SQRT_2);
        }
    }
    return distance;
}

@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let rec = layer_records[input.record];
    let dims = vec2<i32>(textureDimensions(atlas_page)) - vec2<i32>(1, 1);
    let texel = clamp(
        vec2<i32>(input.position.xy) + vec2<i32>(rec.atlas_shift.xy),
        vec2<i32>(0, 0),
        dims,
    );
    let src = textureLoad(atlas_page, texel, 0);
    var factor = rec.origin_opacity.z;
    if rec.origin_opacity.w > 0.5 {
        let p = input.position.xy - rec.origin_opacity.xy;
        factor *= ramp(boundary(p, rec.edges, rec.corners, rec.flags.x));
    }
    return src * factor;
}
