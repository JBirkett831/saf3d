// The sky for a direction: gradient, sun and haze, ported from
// trace/sky.rs (clouds are left out of the preview). Colours stay linear
// until `to_srgb` at the very end, as in the tracer.
//
// preview.frag is built with this file in front of it for these functions;
// built alone with SKY_MAIN defined, it is the full-screen sky pass.
uniform vec3 sun_dir;
uniform vec3 sun_light;    // SkyShade::sun_light: colour × strength, dimmed and warmed low
uniform vec3 sky_top;
uniform vec3 sky_horizon;
uniform float haze;
uniform vec3 haze_colour;
uniform vec3 cam;

const float SUN_RADIUS = 0.0092502; // 0.53 degrees
const float SKY_HAZE_LENGTH = 4000.0;

vec3 sky_background(vec3 d) {
    vec3 c = d.y >= 0.0
        ? mix(sky_horizon, sky_top, pow(d.y, 0.6))
        : mix(sky_horizon, sky_horizon * 0.6, -d.y);
    float ang = acos(clamp(dot(d, sun_dir), -1.0, 1.0));
    float disc = 1.0 - smoothstep(SUN_RADIUS * 0.85, SUN_RADIUS * 1.15, ang);
    float glow = 0.30 * exp(-ang * 14.0) + 0.03 * exp(-ang * 5.0);
    float above = smoothstep(-0.02, 0.0, d.y);
    return c + sun_light * (disc * 8.0 + glow) * above;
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
