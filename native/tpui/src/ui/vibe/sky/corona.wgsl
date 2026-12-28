struct Params {
    view: vec4f,
    clock: vec4f,
    inner: vec4f,
    outer: vec4f,
}
@group(0) @binding(0) var<uniform> s: Params;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) point: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv * s.view.xy - s.view.zw);
}

fn hash(p: vec2f) -> f32 {
    var v = fract(p.xyx * vec3f(.1031, .1030, .0973));
    v += dot(v, v.yzx + 33.33);
    return fract((v.x + v.y) * v.z);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let a = f * f * (3. - 2. * f);
    return mix(mix(hash(i), hash(i + vec2f(1., 0.)), a.x),
               mix(hash(i + vec2f(0., 1.)), hash(i + vec2f(1.)), a.x), a.y);
}

fn rotate(p: vec2f, angle: f32) -> vec2f {
    let d = vec2f(cos(angle), sin(angle));
    return p * d.x + vec2f(-p.y, p.x) * d.y;
}

@fragment
fn fragment(v: Vertex) -> @location(0) vec4f {
    let p = v.point;
    let r = length(p);
    if r < .996 || r > 3.4 { return vec4f(0.); }

    let t = s.clock.x;
    let spin = s.clock.y;
    let energy = s.clock.z;
    let burst = s.clock.w;
    let n = p / r;
    let h = max(0., r - 1.);
    let a = rotate(n, -spin * .34 - t * .09);
    let side = pow(abs(n.x), 1.5);
    let temperature = smoothstep(-.75, .75, a.x * a.y * 2.);
    let hue = mix(s.inner.rgb, s.outer.rgb, temperature);

    // Shear the noise field around the rim. Advect fine filaments faster than the cloud.
    let q = rotate(a, .94 * log(r)) * (2.7 + h);
    let cloud = noise(q + vec2f(0., spin * .4)) * .62 + noise(q * 2.9 - t * .12) * .38;
    let plume = rotate(a, cloud * .25 + h * .52) * (10. + h * 6.);
    let gas = noise(plume - spin) * .53 + noise(plume * 2.4 + spin * .74) * .31
            + noise(plume * 6.5 - spin * 2.) * .16;
    let rays = noise(rotate(n, h * .16 - .035 * t) * 154. + cloud * 4.);
    let flame = (.024 + .32 * cloud * cloud + .16 * gas) * (.74 + energy * .6);
    let corona = exp2(-h * 2.5 / flame) * (.22 + 1.6 * gas * gas + .3 * rays);
    let mist = exp2(-h * 2.8) * smoothstep(.35, .92, cloud * .75 + gas * .25);
    let veil = 1. - smoothstep(2.4, 3.4, r);
    var color = hue * (corona + .41 * mist) * (.35 + .65 * side);
    color += s.outer.rgb * (rays * rays * .19 + .13 * cloud) * exp2(-h * 2.8) * side;

    // A pressure wave rolls out from the record, pulling a second, finer ridge behind it.
    let wave = burst * (1.2 + 1.6 * burst);
    let d = h - wave + (.5 - gas) * (.014 + .074 * burst);
    let front = exp2(-abs(d) * 66.) + .45 * exp2(-abs(d) * 7.);
    let echo = exp2(-abs(d + .14 * wave) * 150.);
    let wake = exp2(-abs(d + .09) * 8.) * rays * rays;
    let power = smoothstep(0., .09, burst) * (1. - smoothstep(.32, .94, burst));
    let hot = mix(s.inner.rgb, vec3f(1., .9, .74), .55);
    color += power * (hot * front + hue * (.75 * echo + wake)) * (.3 + .9 * side) * (.35 + gas);

    var alpha = 0.;
    color *= veil * (1. - smoothstep(.68, 1.08, abs(p.y)));
    if s.inner.w < .5 {
        alpha = clamp(max(color.r, max(color.g, color.b)), 0., .52);
        color = hue * alpha * .55;
    }
    if s.outer.w > .5 { color = pow(color, vec3f(2.2)); }
    return vec4f(color, alpha);
}
