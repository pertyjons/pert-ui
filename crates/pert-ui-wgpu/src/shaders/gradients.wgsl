// Shared spatial gradient evaluation concatenated into gradient-capable
// shaders (shapes, masks, text masks and strokes); reads group 1.
struct GradientStop {
    components: vec4<f32>,
    exact: vec4<f32>,
    offset: vec4<f32>,
};

struct GradientRecord {
    coefficients: vec4<f32>,
    // linear: [dx, dy, 0, 0]; radial: [rx, ry, inner, 0]; sweep: [cos_s, sin_s, span, 0]
    parameters: vec4<f32>,
    // count, space | (kind << 2), extend, first stop
    settings: vec4<u32>,
};

@group(1) @binding(0) var<storage, read> gradients: array<GradientRecord>;
@group(1) @binding(1) var<storage, read> stops: array<GradientStop>;
@group(1) @binding(2) var<uniform> layer_offset: vec4<f32>;

const FRAC_PI_2: f32 = 1.57079637;
const PI: f32 = 3.14159274;
const TAU: f32 = 6.28318548;
// Largest f32 strictly below TAU (`f32::from_bits(TAU.to_bits() - 1)`).
const TAU_PREV_BITS: u32 = 0x40c90fdau;

fn atan_unit(z: f32) -> f32 {
    let z2 = z * z;
    var p = -0.00405406;
    p = p * z2 + 0.02186123;
    p = p * z2 - 0.05590989;
    p = p * z2 + 0.09642004;
    p = p * z2 - 0.13908534;
    p = p * z2 + 0.19946536;
    p = p * z2 - 0.33329856;
    p = p * z2 + 0.99999934;
    return z * p;
}

fn atan2_pos(y: f32, x: f32) -> f32 {
    let ax = abs(x);
    let ay = abs(y);
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    var a = atan_unit(min(ax, ay) / max(ax, ay));
    a = select(FRAC_PI_2 - a, a, ax >= ay);
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        a = TAU - a;
        if a >= TAU {
            a = bitcast<f32>(TAU_PREV_BITS);
        }
    }
    return a;
}

fn sin_cos_f32(rad: f32) -> vec2<f32> {
    let q = floor(rad / FRAC_PI_2 + 0.5);
    let x = rad - q * FRAC_PI_2;
    let x2 = x * x;
    let s = x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362880.0)))));
    let c = 1.0 + x2 * (-0.5 + x2 * (1.0 / 24.0 + x2 * (-1.0 / 720.0 + x2 * (1.0 / 40320.0))));
    let qi = u32(i32(q)) & 3u;
    if qi == 0u {
        return vec2<f32>(s, c);
    }
    if qi == 1u {
        return vec2<f32>(c, -s);
    }
    if qi == 2u {
        return vec2<f32>(-s, -c);
    }
    return vec2<f32>(-c, s);
}

fn encoded_rgb(c: vec3<f32>) -> vec3<f32> {
    let safe = max(c, vec3<f32>(0.0031308));
    return select(
        1.055 * pow(safe, vec3<f32>(1.0 / 2.4)) - 0.055,
        12.92 * c,
        c <= vec3<f32>(0.0031308),
    );
}

fn decoded_rgb(c: vec3<f32>) -> vec3<f32> {
    let safe = max(c, vec3<f32>(0.04045));
    return select(
        pow((safe + 0.055) / 1.055, vec3<f32>(2.4)),
        c / 12.92,
        c <= vec3<f32>(0.04045),
    );
}

fn linear_from_lab(v: vec3<f32>) -> vec3<f32> {
    let lms = vec3<f32>(
        dot(v, vec3<f32>(1.0, 0.3963377774, 0.2158037573)),
        dot(v, vec3<f32>(1.0, -0.1055613458, -0.0638541728)),
        dot(v, vec3<f32>(1.0, -0.0894841775, -1.291485548)),
    );
    let cube = lms * lms * lms;
    return saturate(vec3<f32>(
        dot(cube, vec3<f32>(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(cube, vec3<f32>(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(cube, vec3<f32>(-0.0041960863, -0.7034186147, 1.707614701)),
    ));
}

// A side within SIDE_TIE rounding steps of its terms' magnitude is a tie and
// reads as zero, as `Gradient::sample` in pert-ui-scene does with the same
// factor: where the terms cancel, a fused multiply-add leaves a residue of
// either sign and an unfused evaluation leaves zero.
const SIDE_TIE: f32 = 4.0 * 1.1920929e-7;

fn tied(value: f32, magnitude: f32) -> f32 {
    return select(value, 0.0, abs(value) <= SIDE_TIE * magnitude);
}

fn boundary_side(
    kind: u32,
    phase: f32,
    displacement: vec2<f32>,
    rotated: vec2<f32>,
    params: vec4<f32>,
    coeff: vec2<f32>,
) -> f32 {
    if kind == 0u {
        let terms = abs(displacement * coeff);
        return tied(dot(displacement - phase * params.xy, coeff), terms.x + terms.y + abs(phase));
    }
    if kind == 2u {
        if rotated.x == 0.0 && rotated.y == 0.0 {
            return select(0.0, -1.0, phase > 0.0);
        }
        let rel = phase * params.z;
        if rel >= TAU - 1e-5 {
            return -1.0;
        }
        let sc = sin_cos_f32(rel);
        return tied(
            sc.y * rotated.y - sc.x * rotated.x,
            abs(sc.y * rotated.y) + abs(sc.x * rotated.x),
        );
    }
    let minor = min(params.x, params.y);
    let radius = (params.z + phase * (1.0 - params.z)) * minor;
    if radius < 0.0 {
        return 1.0;
    }
    var uv = select(
        displacement * (vec2<f32>(minor) / params.xy),
        displacement,
        params.xy == vec2<f32>(minor),
    );
    var r = radius;
    let norm = max(abs(radius), max(abs(uv.x), abs(uv.y)));
    if norm > 1e15 || (norm > 0.0 && norm < 1e-15) {
        uv = uv / norm;
        r = radius / norm;
    }
    let uv2 = dot(uv, uv);
    let r2 = r * r;
    return tied(uv2 - r2, uv2 + r2);
}

// Evaluates the gradient at `raw_pixel` and returns dithered linear straight
// RGBA (or undithered straight RGBA for the solid fallback `settings.x == 0u`).
fn gradient_straight_color(index: u32, raw_pixel: vec2<f32>) -> vec4<f32> {
    let pixel = raw_pixel - layer_offset.xy;
    let coeff = gradients[index].coefficients;
    let settings = gradients[index].settings;
    if settings.x == 0u {
        return coeff;
    }
    let params = gradients[index].parameters;
    let space = settings.y & 3u;
    let kind = settings.y >> 2u;
    let displacement = pixel - coeff.xy;
    var raw = 0.0;
    var rotated = vec2<f32>(0.0);
    if kind == 1u {
        let inner = params.z;
        raw = (length(displacement / params.xy) - inner) / (1.0 - inner);
    } else if kind == 2u {
        let logical = displacement * coeff.zw;
        if logical.x != 0.0 || logical.y != 0.0 {
            let cos_s = params.x;
            let sin_s = params.y;
            let span = params.z;
            let rx = logical.x * cos_s + logical.y * sin_s;
            var ry = -logical.x * sin_s + logical.y * cos_s;
            let ry_mag = abs(logical.x * sin_s) + abs(logical.y * cos_s);
            if rx >= 0.0 && abs(ry) <= SIDE_TIE * ry_mag {
                ry = 0.0;
            }
            rotated = vec2<f32>(rx, ry);
            raw = atan2_pos(ry, rx) / span;
        }
    } else if params.y == 0.0 {
        raw = displacement.x / params.x;
    } else if params.x == 0.0 {
        raw = displacement.y / params.y;
    } else {
        raw = dot(displacement, coeff.zw);
    }
    var cycle = 0.0;
    if settings.z != 0u {
        cycle = floor(raw);
        let nearest = round(raw);
        if abs(raw - nearest) < 0.001 {
            let on_or_after = boundary_side(kind, nearest, displacement, rotated, params, coeff.zw) >= 0.0;
            cycle = select(nearest - 1.0, nearest, on_or_after);
        }
    }
    let reverse = settings.z == 2u && fract(cycle * 0.5) != 0.0;
    let t = saturate(select(raw - cycle, 1.0 - (raw - cycle), reverse));
    var lower = 0u;
    for (var i = 1u; i < settings.x; i += 1u) {
        let offset = stops[settings.w + i].offset.x;
        let phase = cycle + select(offset, 1.0 - offset, reverse);
        if offset != 0.0 && abs(phase - raw) <= 0.001 {
            let side = boundary_side(kind, phase, displacement, rotated, params, coeff.zw);
            if (!reverse && side < 0.0) || (reverse && side > 0.0) {
                break;
            }
        } else if offset > t {
            break;
        }
        lower = i;
    }
    let a = stops[settings.w + lower];
    var c = a.exact;
    // A next stop at the same offset is a hard stop this pixel lies before:
    // the search above decided its side, so the lower stop's color stands.
    if lower + 1u < settings.x && t > a.offset.x {
        let b = stops[settings.w + lower + 1u];
        if b.offset.x > a.offset.x {
            let f = saturate((t - a.offset.x) / (b.offset.x - a.offset.x));
            let mixed = mix(a.components, b.components, f);
            if mixed.a <= 0.0 {
                return vec4<f32>(0.0);
            }
            var rgb = mixed.rgb / mixed.a;
            if space == 0u {
                rgb = linear_from_lab(rgb);
            } else if space == 2u {
                rgb = decoded_rgb(saturate(rgb));
            }
            c = vec4<f32>(rgb, mixed.a);
        }
    }
    if c.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    let xy = vec2<u32>(pixel);
    var rank = 0u;
    for (var bit = 0u; bit < 3u; bit += 1u) {
        let x = (xy.x >> bit) & 1u;
        let y = (xy.y >> bit) & 1u;
        rank = 4u * rank + 2u * (x ^ y) + y;
    }
    let noise = ((f32(rank) + 0.5) / 64.0 - 0.5) / 255.0;
    let srgb = saturate(encoded_rgb(saturate(c.rgb)) + noise);
    return vec4<f32>(decoded_rgb(srgb), c.a);
}

fn gradient_color(index: u32, raw_pixel: vec2<f32>) -> vec4<f32> {
    let c = gradient_straight_color(index, raw_pixel);
    return vec4<f32>(c.rgb * c.a, c.a);
}
