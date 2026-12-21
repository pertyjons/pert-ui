// shares the analytic coverage function and the shape records at group 0.
struct GradientStop {
    components: vec4f,
    exact: vec4f,
    offset: vec4f,
}
struct GradientRecord {
    coefficients: vec4f,
    parameters: vec4f, // linear: [dx, dy, 0, 0]; radial: [rx, ry, inner, 0]; sweep: [cos_s, sin_s, span, 0]
    settings: vec4u, // count, space | (kind << 2), extend, first stop
}
@group(1) @binding(0) var<storage,read> gradients: array<GradientRecord>;

@group(1) @binding(1) var<storage,read> stops: array<GradientStop>;

@group(1) @binding(2) var<uniform> layer_offset: vec4f;

const FRAC_PI_2: f32 = 1.57079637;
const PI: f32 = 3.14159274;
const TAU: f32 = 6.28318548;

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
    var a: f32;
    if ax >= ay {
        a = atan_unit(ay / ax);
    } else {
        a = FRAC_PI_2 - atan_unit(ax / ay);
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        a = TAU - a;
        if a >= TAU {
            a = bitcast<f32>(0x40c90fdau);
        }
    }
    return a;
}

fn sin_cos_f32(rad: f32) -> vec2f {
    let q = floor(rad / FRAC_PI_2 + 0.5);
    let x = rad - q * FRAC_PI_2;
    let x2 = x * x;
    let s = x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362880.0)))));
    let c = 1.0 + x2 * (-0.5 + x2 * (1.0 / 24.0 + x2 * (-1.0 / 720.0 + x2 * (1.0 / 40320.0))));
    let qi = ((i32(q) % 4) + 4) % 4;
    if qi == 0 { return vec2f(s, c); }
    if qi == 1 { return vec2f(c, -s); }
    if qi == 2 { return vec2f(-s, -c); }
    return vec2f(-c, s);
}

fn encoded_rgb(c:vec3f)->vec3f {
    return select(1.055*pow(c,vec3f(1./2.4))-.055,12.92*c,c<=vec3f(.0031308));
}
fn decoded_rgb(c:vec3f)->vec3f {
    return select(pow((c+.055)/1.055,vec3f(2.4)), c/12.92,c<=vec3f(.04045));
}
fn linear_from_lab(v:vec3f)->vec3f {
    let lms=vec3f(dot(v,vec3f(1,.3963377774,.2158037573)),
                  dot(v,vec3f(1,-.1055613458,-.0638541728)),
                  dot(v,vec3f(1,-.0894841775,-1.291485548)));
    let cube=lms*lms*lms;
    return clamp(vec3f(dot(cube,vec3f(4.0767416621,-3.3077115913,.2309699292)),
                       dot(cube,vec3f(-1.2684380046,2.6097574011,-.3413193965)),
                       dot(cube,vec3f(-.0041960863,-.7034186147,1.707614701))),vec3f(0),vec3f(1));
}
// A side within SIDE_TIE rounding steps of its terms' magnitude is a tie and
// reads as zero, as `Gradient::sample` in pert-ui-runtime does with the same
// factor: where the terms cancel, a fused multiply-add leaves a residue of
// either sign and an unfused evaluation leaves zero.
const SIDE_TIE=4.*1.1920929e-7;
fn tied(value:f32, magnitude:f32)->f32 {
    return select(value,0.,abs(value)<=SIDE_TIE*magnitude);
}
fn boundary_side(kind:u32, phase:f32, displacement:vec2f, rotated:vec2f, params:vec4f, coeff:vec2f)->f32 {
    if kind==0u {
        let terms=abs(displacement*coeff);
        return tied(dot(displacement-phase*params.xy,coeff),terms.x+terms.y+abs(phase));
    }
    if kind==2u {
        if rotated.x==0. && rotated.y==0. {
            return select(0., -1., phase>0.);
        }
        let rel=phase*params.z;
        if rel>=TAU-1e-5 {return -1.;}
        let sc=sin_cos_f32(rel);
        return tied(sc.y*rotated.y-sc.x*rotated.x, abs(sc.y*rotated.y)+abs(sc.x*rotated.x));
    }
    let minor=min(params.x,params.y);
    let radius=(params.z+phase*(1.-params.z))*minor;
    if radius<0. {return 1.;}
    var uv=select(displacement*(vec2f(minor)/params.xy),displacement,params.xy==vec2f(minor));
    var r=radius;
    let norm=max(abs(radius),max(abs(uv.x),abs(uv.y)));
    if norm>1e15 || (norm>0. && norm<1e-15) {
        uv=uv/norm;
        r=radius/norm;
    }
    return tied(dot(uv,uv)-r*r,dot(uv,uv)+r*r);
}
fn gradient_color(index:u32,raw_pixel:vec2f)->vec4f {
    let pixel=raw_pixel-layer_offset.xy;
    let coeff=gradients[index].coefficients;
    let settings=gradients[index].settings;
    if settings.x==0u {return vec4f(coeff.rgb*coeff.a,coeff.a);}
    let params=gradients[index].parameters;
    let space=settings.y & 3u;
    let kind=settings.y >> 2u;
    let displacement=pixel-coeff.xy;
    var raw=0.;
    var rotated=vec2f(0.);
    if kind==1u {
        let inner=params.z;
        raw=(length(displacement/params.xy)-inner)/(1.-inner);
    } else if kind==2u {
        let logical=displacement*coeff.zw;
        if logical.x!=0. || logical.y!=0. {
            let cos_s=params.x;
            let sin_s=params.y;
            let span=params.z;
            let rx=logical.x*cos_s+logical.y*sin_s;
            var ry=-logical.x*sin_s+logical.y*cos_s;
            let ry_mag=abs(logical.x*sin_s)+abs(logical.y*cos_s);
            if rx>=0. && abs(ry)<=SIDE_TIE*ry_mag {
                ry=0.;
            }
            rotated=vec2f(rx,ry);
            raw=atan2_pos(ry,rx)/span;
        }
    } else if params.y==0. {
        raw=displacement.x/params.x;
    } else if params.x==0. {
        raw=displacement.y/params.y;
    } else {
        let delta=displacement*coeff.zw;
        raw=delta.x+delta.y;
    }
    var cycle=0.;
    if settings.z!=0u {
        cycle=floor(raw);
        let nearest=round(raw);
        if abs(raw-nearest)<0.001 {
            cycle=select(nearest-1.,nearest,boundary_side(kind,nearest,displacement,rotated,params,coeff.zw)>=0.);
        }
    }
    let reverse=settings.z==2u && fract(cycle*.5)!=0.;
    let t=clamp(select(raw-cycle,1.-(raw-cycle),reverse),0.,1.);
    var lower=0u;
    for(var i=1u;i<settings.x;i++){
        let offset=stops[settings.w+i].offset.x;
        let phase=cycle+select(offset,1.-offset,reverse);
        if offset!=0. && abs(phase-raw)<=0.001 {
            let side=boundary_side(kind,phase,displacement,rotated,params,coeff.zw);
            if ((!reverse && side < 0.0) || (reverse && side > 0.0)) {break;}
        } else if offset>t {break;}
        lower=i;
    }
    let a=stops[settings.w+lower];
    var c=a.exact;
    // A next stop at the same offset is a hard stop this pixel lies before:
    // the search above decided its side, so the lower stop's color stands.
    if lower+1u<settings.x && t>a.offset.x && stops[settings.w+lower+1u].offset.x>a.offset.x {
        let b=stops[settings.w+lower+1u];
        let f=clamp((t-a.offset.x)/(b.offset.x-a.offset.x),0.,1.);
        let mixed=mix(a.components,b.components,f);
        if mixed.a<=0. {return vec4f(0);}
        var rgb=mixed.rgb/mixed.a;
        if space==0u {rgb=linear_from_lab(rgb);}
        if space==2u {rgb=decoded_rgb(clamp(rgb,vec3f(0),vec3f(1)));}
        c=vec4f(rgb,mixed.a);
    }
    let xy=vec2u(pixel);
    var rank=0u;
    for(var bit=0u;bit<3u;bit++){
        let x=(xy.x>>bit)&1u;
        let y=(xy.y>>bit)&1u;
        rank=4u*rank+2u*(x^y)+y;
    }
    let noise=((f32(rank)+.5)/64.-.5)/255.;
    let srgb=clamp(encoded_rgb(clamp(c.rgb,vec3f(0),vec3f(1)))+noise,vec3f(0),vec3f(1));
    return vec4f(decoded_rgb(srgb)*c.a,c.a);
}
