struct Params {
    view: vec4f,
    clock: vec4f,
    inner: vec4f,
    outer: vec4f,
    lens: vec4f,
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

// The light source is just beyond the planet's horizon.
fn horizon(p: vec2f, t: f32, hue: vec3f) -> vec3f {
    let width = s.view.x * .5;
    let radius = clamp((width-1.)*.36, .18, .54);
    let center = vec2f(width*.87 + .12*sin(.12*t), -.69 + .13*cos(t*.16));
    let u = (p-center)/radius;
    let r = length(u);
    if r > 2.5 { return vec3f(0.); }
    let sun = normalize(vec2f(-.85,.43+.24*sin(.21*t)));
    let light = max(0., dot(sun,u) / max(.01,r));
    let air = vec3f(1.,.54,.2);
    let rim = mix(hue,air,light*light);
    let altitude = abs(r-1.);
    var color = rim*(.09+light*light)*(.94*exp2(-altitude*96.) + .3*exp2(-altitude*12.));
    if r < 1. {
        let globe = vec3f(u, sqrt(max(0.,1.-r*r)));
        let shade = max(0., dot(globe, vec3f(sun,-.78)));
        let q = rotate(u, .25) * vec2f(4.,18.) + vec2f(.14*t,globe.z*2.4);
        let clouds = noise(q + noise(q*.53)) * .45 + noise(q*3.)*.25 + noise(q*7.2)*.3;
        color += (.04+shade*shade)*mix(hue, air, shade) * clouds*.55;
    }
    let flare = u-sun;
    color += vec3f(1.,.82,.53)*(exp2(-length(flare)*9.) + .6*exp2(-length(flare*vec2f(1.7,130.))));
    return color * (1.-smoothstep(1.8,2.5,r));
}

@fragment
fn fragment(v: Vertex) -> @location(0) vec4f {
    let delta = v.point - s.lens.xy;
    let square = dot(delta,delta) * s.lens.w * s.lens.w;
    let edgeFade = max(0., 1. - square / 25600.);
    let pull = s.lens.z * edgeFade * edgeFade * min(3.6, 3969. / (square + 256.));
    let p = v.point - delta * (pull * inverseSqrt(1. + pull*pull));
    let r = length(p);
    // It has faded out completely at 1.1, see the end.
    if r < .996 || abs(p.y) >= 1.1 { return vec4f(0.); }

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
    let power = smoothstep(0., .09, burst) * (1. - smoothstep(.32, .94, burst));
    let hot = mix(s.inner.rgb, vec3f(1., .9, .74), .55);
    if power > 0. {
        let wave = burst * (1.2 + 1.6 * burst);
        let d = h - wave + (.5 - gas) * (.014 + .074 * burst);
        let front = exp2(-abs(d) * 66.) + .45 * exp2(-abs(d) * 7.);
        let echo = exp2(-abs(d + .14 * wave) * 150.);
        let wake = exp2(-abs(d + .09) * 8.) * rays * rays;
        color += power * (hot * front + hue * (.75 * echo + wake)) * (.3 + .9 * side) * (.35 + gas);
    }

    // Parallel planes above and below the lens stretch into the distance.
    let ray = rotate(p, .24 - .13*sin(t*.23));
    let plane = vec2f(ray.x, 1.) / max(.04,abs(ray.y));
    let cells = plane*vec2f(1.5, 2.2) - vec2f(0., spin);
    let lines = abs(fract(cells+.5)-.5);
    let edge = min(lines.x,lines.y) / (1.+plane.y*.32);
    let beam = exp2(-edge*105.) + .25*exp2(-edge*19.);
    let floorGlow = smoothstep(.14,.65,abs(ray.y)) * smoothstep(.08,.51,h);
    let glass = hash(floor(cells));
    let lattice = (.15*beam + .045*glass*glass) * floorGlow * mix(hue,hot,.42);
    var alpha = 0.;
    color = color * veil + lattice + horizon(p,t,hue);
    color *= 1. - smoothstep(.85, 1.1, abs(p.y));
    if s.inner.w < .5 {
        alpha = clamp(max(color.r, max(color.g, color.b)), 0., .52);
        color = hue * alpha * .55;
    }
    if s.outer.w > .5 { color = pow(color, vec3f(2.2)); }
    return vec4f(color, alpha);
}
