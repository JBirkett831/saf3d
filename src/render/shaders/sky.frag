// The sky for a direction: gradient, stars, moon, sun, glow, rainbow and
// haze, ported from trace/sky.rs (clouds are left out of the preview).
// Colours stay linear until `to_srgb` at the very end, as in the tracer.
//
// preview.frag is built with this file in front of it for these functions;
// built alone with SKY_MAIN defined, it is the full-screen sky pass.
uniform vec3 sun_dir;
uniform vec3 sun_light;    // SkyShade::sun_light: colour × strength, dimmed and warmed low
uniform vec3 sky_top;      // SkyShade::top and ::horizon: darkened at night
uniform vec3 sky_horizon;
uniform float haze;
uniform vec3 haze_colour;
uniform vec3 cam;
uniform float sun_glow;    // 0..1
uniform vec3 moon_dir;
uniform float moon_phase;  // 0..1; below 0, no moon
uniform float star_density; // 0: no stars
uniform float rainbow;     // SkyShade::rainbow: 0 for none

const float SUN_RADIUS = 0.0092502; // 0.53 degrees
const float MOON_RADIUS = 0.0043633; // 0.25 degrees
const float GLOW_ANGLE = 0.1047198; // 6 degrees
const float SKY_HAZE_LENGTH = 4000.0;
const float STAR_CELLS = 300.0;
const float STAR_SHARE = 0.04;
const float STAR_RADIUS = 0.0010472; // 0.06 degrees
const uint STAR_SEED = 0x5a3d57a5u;
const float PI = 3.14159265;
const float RAINBOW_BRIGHT = 1.0; // sky::RAINBOW_BRIGHT

// sample::hash and sample::unit.
uint sky_hash(uint v) {
    v ^= v >> 16;
    v *= 0x7feb352du;
    v ^= v >> 15;
    v *= 0x846ca68bu;
    v ^= v >> 16;
    return v;
}

float sky_unit(uint v) {
    return float(v >> 8) / 16777216.0;
}

// sky::star: the seeded star field, a cell of a cube face at a time.
vec3 sky_star(vec3 d) {
    vec3 a = abs(d);
    uint face;
    vec2 uv;
    if (a.x >= a.y && a.x >= a.z) {
        face = d.x < 0.0 ? 1u : 0u;
        uv = d.yz / a.x;
    } else if (a.y >= a.z) {
        face = d.y < 0.0 ? 3u : 2u;
        uv = d.xz / a.y;
    } else {
        face = d.z < 0.0 ? 5u : 4u;
        uv = d.xy / a.z;
    }
    vec2 g = clamp(floor((uv * 0.5 + 0.5) * STAR_CELLS), 0.0, STAR_CELLS - 1.0);
    uint h = sky_hash(uint(g.x) + sky_hash(uint(g.y) + sky_hash(face + STAR_SEED)));
    if (sky_unit(h) >= star_density * STAR_SHARE) {
        return vec3(0.0);
    }
    uint h2 = sky_hash(h ^ 0x68e31da4u);
    uint h3 = sky_hash(h ^ 0x1b873593u);
    uint h4 = sky_hash(h2 ^ 0x85ebca6bu);
    uint h5 = sky_hash(h3 ^ 0xc2b2ae35u);
    vec2 st = (g + 0.35 + 0.3 * vec2(sky_unit(h2), sky_unit(h3))) / STAR_CELLS * 2.0 - 1.0;
    vec3 s;
    if (face == 0u) s = vec3(1.0, st);
    else if (face == 1u) s = vec3(-1.0, st);
    else if (face == 2u) s = vec3(st.x, 1.0, st.y);
    else if (face == 3u) s = vec3(st.x, -1.0, st.y);
    else if (face == 4u) s = vec3(st, 1.0);
    else s = vec3(st, -1.0);
    float ang = length(d - normalize(s));
    if (ang >= STAR_RADIUS) {
        return vec3(0.0);
    }
    float k = (1.0 - smoothstep(0.0, STAR_RADIUS, ang))
        * (0.25 + 1.75 * pow(sky_unit(h4), 3.0));
    return mix(vec3(0.75, 0.85, 1.0), vec3(1.0, 0.9, 0.75), sky_unit(h5)) * k;
}

// sky::moon_disc: a ball lit from its phase, over sky `c`.
vec3 sky_moon(vec3 c, vec3 d) {
    float ang = length(d - moon_dir);
    float a = (1.0 - smoothstep(MOON_RADIUS * 0.85, MOON_RADIUS * 1.15, ang))
        * smoothstep(-0.02, 0.0, d.y);
    if (a <= 0.0) {
        return c;
    }
    vec3 right = cross(vec3(0.0, 1.0, 0.0), moon_dir);
    right = length(right) > 1e-6 ? normalize(right) : vec3(1.0, 0.0, 0.0);
    vec3 up = cross(moon_dir, right);
    float x = dot(d, right) / MOON_RADIUS;
    float y = dot(d, up) / MOON_RADIUS;
    float z = sqrt(max(1.0 - x * x - y * y, 0.0));
    float th = PI * (1.0 - moon_phase);
    float lit = smoothstep(0.0, 0.16, x * sin(th) + z * cos(th));
    return mix(c, vec3(0.010, 0.012, 0.016) + vec3(1.3, 1.32, 1.4) * lit, a);
}

// sky::bow_colour: violet (0) to red (1), about as bright throughout.
vec3 sky_bow(float t) {
    float h = 4.5 * (1.0 - t);
    vec3 k = mod(vec3(5.0, 3.0, 1.0) + h, 6.0);
    vec3 c = 1.0 - clamp(min(k, 4.0 - k), 0.0, 1.0);
    return c * 1.5 / (c.r + c.g + c.b);
}

vec3 sky_background(vec3 d) {
    vec3 c = d.y >= 0.0
        ? mix(sky_horizon, sky_top, pow(d.y, 0.6))
        : mix(sky_horizon, sky_horizon * 0.6, -d.y);
    if (star_density > 0.0 && d.y > 0.0) {
        float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
        float vis = (1.0 - smoothstep(0.05, 0.1, lum)) * smoothstep(0.0, 0.02, d.y);
        if (vis > 0.0) {
            c += sky_star(d) * vis;
        }
    }
    if (moon_phase >= 0.0) {
        c = sky_moon(c, d);
    }
    float ang = acos(clamp(dot(d, sun_dir), -1.0, 1.0));
    float disc = 1.0 - smoothstep(SUN_RADIUS * 0.85, SUN_RADIUS * 1.15, ang);
    float glow = 0.30 * exp(-ang * 14.0) + 0.03 * exp(-ang * 5.0);
    float above = smoothstep(-0.02, 0.0, d.y);
    float k = (disc * 8.0 + glow) * above + sun_glow * exp(-ang / GLOW_ANGLE) * above;
    if (rainbow > 0.0 && d.y > 0.0) {
        float bow_ang = degrees(acos(clamp(-dot(d, sun_dir), -1.0, 1.0)));
        float t = (bow_ang - 41.0) / 2.0;
        if (t > 0.0 && t < 1.0) {
            c += sun_light * sky_bow(t) * rainbow * RAINBOW_BRIGHT * sin(PI * t) * above;
        }
    }
    return c + sun_light * k;
}

// Haze over `t` world units along unit direction `d`; t < 0 is the sky.
vec3 sky_haze(vec3 c, vec3 d, float t) {
    if (haze <= 0.0) {
        return c;
    }
    float teff = t >= 0.0 ? t : SKY_HAZE_LENGTH * pow(1.0 - max(d.y, 0.0), 4.0);
    return mix(c, haze_colour, 1.0 - exp(-haze * teff / 150.0));
}

// Linear to sRGB, clamped, as trace::to_srgb.
vec3 to_srgb(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    vec3 hi = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return mix(c * 12.92, hi, step(0.0031308, c));
}

#ifdef SKY_MAIN
uniform vec2 viewport;   // physical px
uniform vec3 cam_right;  // Camera::ray_basis: scaled by the field of view
uniform vec3 cam_up;
uniform vec3 cam_fwd;
out vec4 frag;

void main() {
    vec2 uv = gl_FragCoord.xy / viewport * 2.0 - 1.0;
    vec3 d = normalize(cam_fwd + cam_right * uv.x + cam_up * uv.y);
    frag = vec4(to_srgb(sky_haze(sky_background(d), d, -1.0)), 1.0);
}
#endif
