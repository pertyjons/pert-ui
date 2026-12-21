// Shared analytic signed-distance helpers concatenated ahead of shaders that
// evaluate rectangle boundaries or exact axis-aligned Euclidean lengths.
const SQRT_2: f32 = 1.4142135623730951;

// The coverage of a distance: one pixel wide, centered on the boundary.
fn ramp(distance: f32) -> f32 {
    return saturate(0.5 - distance);
}

// The length of (x, y); with a zero component it is the other one's magnitude,
// without a square root, so axis-aligned distances stay exact.
fn span(x: f32, y: f32) -> f32 {
    if x == 0.0 {
        return abs(y);
    }
    if y == 0.0 {
        return abs(x);
    }
    return sqrt(x * x + y * y);
}

// The signed distance bound of a rectangle boundary with per-corner sizes.
fn boundary(p: vec2<f32>, edges: vec4<f32>, sizes: vec4<f32>, kinds: u32) -> f32 {
    let qx = max(edges.x - p.x, p.x - edges.z);
    let qy = max(edges.y - p.y, p.y - edges.w);
    var distance = min(max(qx, qy), 0.0) + span(max(qx, 0.0), max(qy, 0.0));
    if kinds == 0u {
        return distance;
    }
    for (var corner = 0u; corner < 4u; corner += 1u) {
        let size = sizes[corner];
        if size <= 0.0 {
            continue;
        }
        let east = corner == 1u || corner == 2u;
        let south = corner >= 2u;
        // How far `p` lies inward of the corner's edges, per axis.
        let ix = select(p.x - edges.x, -(p.x - edges.z), east);
        let iy = select(p.y - edges.y, -(p.y - edges.w), south);
        let kind = (kinds >> (2u * corner)) & 3u;
        if kind == 1u {
            if ix < size && iy < size {
                distance = max(distance, span(ix - size, iy - size) - size);
            }
        } else if kind == 2u {
            distance = max(distance, (size - ix - iy) / SQRT_2);
        }
    }
    return distance;
}
