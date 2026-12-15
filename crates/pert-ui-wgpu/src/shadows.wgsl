// Analytic inner and outer box shadows: fixed-size records read from a storage buffer
// by instance index. Mirrors `pert_ui_scene::PreparedShadow::coverage` in
// `f32` and in the same operation order; `shadows.rs` documents the record.
struct Shadow {
    // The drawn part of the span in normalized device coordinates: l, t, r, b.
    ndc: vec4<f32>,
    // Span origin (x, y) in frame pixels; effective sigma (0 = unblurred); unused.
    origin_sigma: vec4<f32>,
    // Premultiplied linear RGBA shadow color.
    color: vec4<f32>,
    // Prepared shadow-box edges (x0, y0, x1, y1) relative to span origin.
    edges: vec4<f32>,
    // Corner sizes clockwise from top-left: tl, tr, br, bl.
    corners: vec4<f32>,
    receiver_edges: vec4<f32>,
    receiver_corners: vec4<f32>,
    // Corner kinds packed 2 bits each from top-left clockwise (1 round, 2 cut).
    flags: vec4<u32>,
};
@group(0) @binding(0) var<storage, read> shadows: array<Shadow>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) record: u32,
};

@vertex fn vertex(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) record: u32,
) -> VertexOutput {
    let ndc = shadows[record].ndc;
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
const FRAC_1_SQRT_2: f32 = 0.7071067811865476;
const INV_SQRT_2PI: f32 = 0.3989423;

var<private> GL8_X: array<f32, 8> = array<f32, 8>(
    -0.96028986,
    -0.7966665,
    -0.5255324,
    -0.18343464,
    0.18343464,
    0.5255324,
    0.7966665,
    0.96028986,
);

var<private> GL8_W: array<f32, 8> = array<f32, 8>(
    0.10122854,
    0.22238103,
    0.31370664,
    0.36268378,
    0.36268378,
    0.31370664,
    0.22238103,
    0.10122854,
);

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

fn boundary_distance(p: vec2<f32>, edges: vec4<f32>, sizes: vec4<f32>, kinds: u32) -> f32 {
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

// Abramowitz & Stegun 7.1.26 approximation to erf(x).
fn erf_f32(x: f32) -> f32 {
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let poly = ((((1.0614054 * t - 1.453152) * t + 1.4214137) * t - 0.28449672) * t + 0.2548296) * t;
    let y = 1.0 - poly * exp(-a * a);
    return select(y, -y, x < 0.0);
}

fn gauss_interval(p: f32, a: f32, b: f32, inv_s2: f32) -> f32 {
    return 0.5 * (erf_f32((p - a) * inv_s2) - erf_f32((p - b) * inv_s2));
}

fn corner_inset(d: f32, r: f32, kind: u32) -> f32 {
    if r <= 0.0 || d >= r || kind == 0u {
        return 0.0;
    }
    let dc = max(d, 0.0);
    if kind == 1u {
        return r - sqrt(max(0.0, dc * (2.0 * r - dc)));
    }
    return r - dc;
}

// `ends`: 0 = top, 1 = bottom, 2 = both.
fn integrate_band(
    p: vec2<f32>,
    edges: vec4<f32>,
    corners: vec4<f32>,
    kinds: u32,
    a: f32,
    b: f32,
    ends: u32,
    inv_sigma: f32,
    inv_s2: f32,
    inner: bool,
) -> f32 {
    let mid = 0.5 * (a + b);
    let half = 0.5 * (b - a);
    let k0 = kinds & 3u;
    let k1 = (kinds >> 2u) & 3u;
    let k2 = (kinds >> 4u) & 3u;
    let k3 = (kinds >> 6u) & 3u;
    var acc = 0.0;
    var weight = 0.0;
    for (var i = 0u; i < 8u; i += 1u) {
        let y = mid + half * GL8_X[i];
        var il = 0.0;
        var ir = 0.0;
        if ends == 0u {
            il = corner_inset(y - edges.y, corners.x, k0);
            ir = corner_inset(y - edges.y, corners.y, k1);
        } else if ends == 1u {
            il = corner_inset(edges.w - y, corners.w, k3);
            ir = corner_inset(edges.w - y, corners.z, k2);
        } else {
            il = max(
                corner_inset(y - edges.y, corners.x, k0),
                corner_inset(edges.w - y, corners.w, k3),
            );
            ir = max(
                corner_inset(y - edges.y, corners.y, k1),
                corner_inset(edges.w - y, corners.z, k2),
            );
        }
        let xl = edges.x + il;
        let xr = edges.z - ir;
        let dy = (p.y - y) * inv_sigma;
        let gy = exp(-0.5 * dy * dy) * (INV_SQRT_2PI * inv_sigma);
        let w = GL8_W[i] * gy;
        weight += w;
        if xr > xl {
            acc += w * gauss_interval(p.x, xl, xr, inv_s2);
        }
    }
    // Normalize the hole's weights as in BandNodes::new.
    if inner && weight > 0.0 {
        return acc * (gauss_interval(p.y, a, b, inv_s2) / weight);
    }
    return acc * half;
}

@fragment fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let s = shadows[input.record];
    let p = input.position.xy - s.origin_sigma.xy;
    let coverage = box_coverage(s, p);
    if s.flags.z == 0u {
        return s.color * coverage;
    }
    let receiver = ramp(boundary_distance(p, s.receiver_edges, s.receiver_corners, s.flags.y));
    let rim = select(receiver * (1.0 - coverage), max(0.0, receiver - coverage), s.origin_sigma.z == 0.0);
    return s.color * rim;
}

fn box_coverage(s: Shadow, p: vec2<f32>) -> f32 {
    let sigma = s.origin_sigma.z;
    if sigma == 0.0 {
        return ramp(boundary_distance(p, s.edges, s.corners, s.flags.x));
    }
    let inv_sigma = 1.0 / sigma;
    let inv_s2 = inv_sigma * FRAC_1_SQRT_2;
    let gx = gauss_interval(p.x, s.edges.x, s.edges.z, inv_s2);
    let r_top = max(s.corners.x, s.corners.y);
    let r_bot = max(s.corners.z, s.corners.w);
    let mid_lo = s.edges.y + r_top;
    let mid_hi = s.edges.w - r_bot;
    let m = 4.0 * sigma;
    var cov = 0.0;
    if mid_lo < mid_hi {
        cov = gauss_interval(p.y, mid_lo, mid_hi, inv_s2) * gx;
        if r_top > 0.0 {
            let a = max(s.edges.y, p.y - m);
            let b = min(mid_lo, p.y + m);
            if b > a {
                let need_x = (s.corners.x > 0.0 && p.x < s.edges.x + s.corners.x + m)
                    || (s.corners.y > 0.0 && p.x > s.edges.z - s.corners.y - m);
                if need_x {
                    cov += integrate_band(p, s.edges, s.corners, s.flags.x, a, b, 0u, inv_sigma, inv_s2, s.flags.z != 0u);
                } else {
                    cov += gauss_interval(p.y, a, b, inv_s2) * gx;
                }
            }
        }
        if r_bot > 0.0 {
            let a = max(mid_hi, p.y - m);
            let b = min(s.edges.w, p.y + m);
            if b > a {
                let need_x = (s.corners.w > 0.0 && p.x < s.edges.x + s.corners.w + m)
                    || (s.corners.z > 0.0 && p.x > s.edges.z - s.corners.z - m);
                if need_x {
                    cov += integrate_band(p, s.edges, s.corners, s.flags.x, a, b, 1u, inv_sigma, inv_s2, s.flags.z != 0u);
                } else {
                    cov += gauss_interval(p.y, a, b, inv_s2) * gx;
                }
            }
        }
    } else {
        let a = max(s.edges.y, p.y - m);
        let b = min(s.edges.w, p.y + m);
        if b > a {
            let left_r = max(s.corners.x, s.corners.w);
            let right_r = max(s.corners.y, s.corners.z);
            let need_x = (left_r > 0.0 && p.x < s.edges.x + left_r + m)
                || (right_r > 0.0 && p.x > s.edges.z - right_r - m);
            if need_x {
                cov = integrate_band(p, s.edges, s.corners, s.flags.x, a, b, 2u, inv_sigma, inv_s2, s.flags.z != 0u);
            } else {
                cov = gauss_interval(p.y, a, b, inv_s2) * gx;
            }
        }
    }
    return clamp(cov, 0.0, 1.0);
}
