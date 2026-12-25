// Analytic shapes: records of prepared shapes, read from a storage buffer by
// instance index; each strip around a rectangle's large solid box has one
// record, and the box itself is drawn by the fill pipeline. The fragment
// stage evaluates, in f32 and in the same order, the formulas of
// `pert_ui_scene::PreparedShape::coverage`, which is the reference;
// `shapes.rs` documents the record.
struct Shape {
    // The drawn part of the span, its corners in normalized device
    // coordinates: left, top, right, bottom.
    ndc: vec4<f32>,
    // The span's origin in attachment pixels (x, y), the thin-stroke factor, unused.
    origin: vec4<f32>,
    // Premultiplied linear paints.
    fill: vec4<f32>,
    border: vec4<f32>,
    // Rectangle: outer edges. Arc: center, radius, half width. Triangle: two vertices.
    a: vec4<f32>,
    // Rectangle: outer corner sizes. Arc: middle (cos, sin), half sweep (cos, sin).
    // Triangle: the third vertex, the winding sign.
    b: vec4<f32>,
    // Rectangle: inner edges.
    c: vec4<f32>,
    // Rectangle: inner corner sizes.
    d: vec4<f32>,
    // Kind (0 rectangle, 1 arc, 2 triangle); rectangle: inner (0 no border,
    // 1 all border, 2 inner area), arc: 1 for a full circle; corner kinds,
    // two bits each from the top left clockwise (1 round, 2 cut); unused.
    flags: vec4<u32>,
};
@group(0) @binding(0) var<storage, read> shapes: array<Shape>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat, either) record: u32,
};

@vertex fn vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) record: u32) -> VertexOutput {
    let ndc = shapes[record].ndc;
    // Triangle strip: (l,t) (l,b) (r,t) (r,b).
    let right = (vertex & 2u) != 0u;
    let bottom = (vertex & 1u) != 0u;
    var output: VertexOutput;
    output.position = vec4<f32>(select(ndc.x, ndc.z, right), select(ndc.y, ndc.w, bottom), 0.0, 1.0);
    output.record = record;
    return output;
}

// Returns `(outer_coverage, border_band_coverage)` at span-relative pixel `p`.
fn shape_coverage(shape: Shape, p: vec2<f32>) -> vec2<f32> {
    if shape.flags.x == 0u {
        let outer = ramp(boundary(p, shape.a, shape.b, shape.flags.z));
        if outer <= 0.0 {
            return vec2<f32>(0.0);
        }
        var inside = outer;
        if shape.flags.y == 1u {
            inside = 0.0;
        } else if shape.flags.y == 2u {
            inside = min(ramp(boundary(p, shape.c, shape.d, shape.flags.z)), outer);
        }
        return vec2<f32>(outer, outer - inside);
    }
    if shape.flags.x == 1u {
        let d = p - shape.a.xy;
        let radius = shape.a.z;
        let half_width = shape.a.w;
        var distance: f32;
        if shape.flags.y == 1u {
            distance = abs(span(d.x, d.y) - radius);
        } else {
            // Rotate so the sweep's middle lies on +x, and fold.
            let px = d.x * shape.b.x + d.y * shape.b.y;
            let py = abs(d.y * shape.b.x - d.x * shape.b.y);
            if py * shape.b.z <= px * shape.b.w {
                distance = abs(span(px, py) - radius);
            } else {
                distance = span(px - radius * shape.b.z, py - radius * shape.b.w);
            }
        }
        return vec2<f32>(ramp(distance - half_width) * shape.origin.z, 0.0);
    }
    let vertices = array<vec2<f32>, 3>(shape.a.xy, shape.a.zw, shape.b.xy);
    var nearest_sq = 3.0e38;
    var inside = true;
    for (var index = 0u; index < 3u; index += 1u) {
        let start = vertices[index];
        let edge = vertices[(index + 1u) % 3u] - start;
        let offset = p - start;
        let along = saturate(dot(offset, edge) / dot(edge, edge));
        let delta = offset - edge * along;
        nearest_sq = min(nearest_sq, dot(delta, delta));
        inside = inside && shape.b.z * (edge.x * offset.y - edge.y * offset.x) >= 0.0;
    }
    let nearest = sqrt(nearest_sq);
    return vec2<f32>(ramp(select(nearest, -nearest, inside)), 0.0);
}

@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let shape = shapes[input.record];
    let cov = shape_coverage(shape, input.position.xy - shape.origin.xy);
    if cov.x <= 0.0 {
        return vec4<f32>(0.0);
    }
    return shape.border * cov.y + shape.fill * (cov.x - shape.border.a * cov.y);
}
