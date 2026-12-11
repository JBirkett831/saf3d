// Meshes (kind 0; terrains too), the selection outline (kind 1) and the ground grid
// (kind 2). sky.frag's functions and uniforms come before this. Straight
// alpha out; sRGB.
in vec3 v_world;
in vec3 v_normal;
in vec2 v_uv;
in vec2 v_reach;
in float v_top;
in float v_mirror;
in float v_height;
in vec3 v_obj;
in vec3 v_obj_n;
out vec4 frag;

uniform int kind;
uniform vec3 albedo;      // linear: colour, or the colours' mean when patterned
uniform float gloss;
uniform float shine;
uniform float mirror;
uniform float clear;
uniform float metal;      // 1: mirror reflections tinted by the colour
uniform float opacity;    // >= 0: a volume, drawn see-through at this alpha (< 0: not one)
uniform vec3 ambient;
uniform int lamps;
uniform vec3 lamp_pos[8];
uniform vec3 lamp_colour[8];  // colour × strength
uniform float lamp_range[8];
uniform vec3 lamp_dir[8];    // where a cone points (the light's -y), unit
uniform vec3 lamp_side[8];   // the light's x, unit (a square cone's side)
uniform vec3 lamp_cone[8];   // shape (0 all round, 1 round cone, 2 square), half-angle, softness
// Endless planes melt into the sky toward this distance from the eye (0: not a plane).
uniform float fade_r;
// The grid fades out by this distance from the eye.
uniform float grid_far;
// 1: a picture. Its colour comes from `tex` (sRGB, premultiplied) in place
// of `albedo`, and it is cut out where alpha is under a half, as traced.
uniform int textured;
uniform sampler2D tex;
// 1: a terrain, coloured by its look's bands (linear albedos; gloss and
// shine per band as flats, cliffs, peaks) in place of `albedo`.
uniform highp int terrain;
uniform vec3 flats;
uniform vec3 cliffs;
uniform vec3 peaks;
uniform vec3 band_gloss;
uniform vec3 band_shine;
uniform float cliff_slope;  // degrees
uniform float snow_line;    // height 0..1
// A body's picture texture (unit 2: SRGB8_ALPHA8, read linear; repeating) in place of
// `albedo`, wrapped as surface::texture_uv: -1 none, 0 Flat, 1 Box,
// 2 Cylinder, 3 Sphere.
uniform highp int mapping;
uniform float tex_scale;
uniform sampler2D body_tex;

// #111: the outline and the grid.
const vec3 INK = vec3(17.0 / 255.0);

// sRGB to linear, the inverse of to_srgb.
vec3 to_linear(vec3 c) {
    vec3 hi = pow((c + 0.055) / 1.055, vec3(2.4));
    return mix(c / 12.92, hi, step(0.04045, c));
}

float grid_lines(vec2 g) {
    vec2 w = max(fwidth(g), vec2(1e-6));
    vec2 a = abs(fract(g - 0.5) - 0.5) / w;
    float line = 1.0 - min(min(a.x, a.y), 1.0);
    // Lines closer than a few pixels apart fade rather than shimmer.
    return line * (1.0 - smoothstep(0.15, 0.45, max(w.x, w.y)));
}

// How much of lamp i's light leaves along unit d (from the light): 1 for
// a point light; for a cone, full within (1 - softness) of the half-angle,
// fading (smoothstep) to none at it. As the tracer's Lamp::beam_toward.
float cone_fade(int i, vec3 d) {
    vec3 c = lamp_cone[i];
    if (c.x < 0.5) {
        return 1.0;
    }
    float down = dot(d, lamp_dir[i]);
    if (down <= 0.0) {
        return 0.0;
    }
    float ang;
    if (c.x < 1.5) {
        ang = acos(clamp(down, -1.0, 1.0));
    } else {
        vec3 z = cross(lamp_side[i], -lamp_dir[i]);
        ang = atan(max(abs(dot(d, lamp_side[i])), abs(dot(d, z))), down);
    }
    float inner = c.y * (1.0 - c.z);
    if (ang >= c.y) {
        return 0.0;
    }
    if (ang <= inner) {
        return 1.0;
    }
    float t = (ang - inner) / (c.y - inner);
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

// Texture point (u, v), v down, before tiling (the sampler repeats).
vec2 flat_uv(float a, float b) {
    return vec2((a / tex_scale + 1.0) * 0.5, (1.0 - b / tex_scale) * 0.5);
}

float sign_of(float x) {
    return x < 0.0 ? -1.0 : 1.0;
}

// The body's texture colour, linear. Call in uniform control flow (it
// takes derivatives).
vec3 body_colour() {
    vec3 p = v_obj;
    vec3 n = v_obj_n;
    if (fade_r > 0.0) {
        // An endless plane: the tracer's local is the world point less its
        // height, and its normal is up.
        p = vec3(v_world.x, 0.0, v_world.z);
        n = vec3(0.0, 1.0, 0.0);
    }
    vec3 a = abs(n);
    vec2 uv;
    bool around = mapping >= 2;
    if (mapping == 0) {
        uv = flat_uv(p.x, p.y);
    } else if (mapping == 1) {
        if (a.x >= a.y && a.x >= a.z) {
            uv = flat_uv(-p.z * sign_of(n.x), p.y);
        } else if (a.y >= a.z) {
            uv = flat_uv(p.x, -p.z * sign_of(n.y));
        } else {
            uv = flat_uv(p.x * sign_of(n.z), p.y);
        }
    } else {
        float u = atan(p.x, p.z) / 6.2831853 + 0.5;
        float v;
        if (mapping == 2) {
            v = (1.0 - p.y / tex_scale) * 0.5;
        } else {
            // The poles take the top and bottom rows (no wrapping round).
            float half_row = 0.5 / float(textureSize(body_tex, 0).y);
            v = clamp(acos(clamp(p.y / max(length(p), 1e-9), -1.0, 1.0)) / 3.1415927,
                      half_row, 1.0 - half_row);
        }
        uv = vec2(u, v);
    }
    vec2 dx = dFdx(uv);
    vec2 dy = dFdy(uv);
    if (around) {
        // Across the seam where u jumps from 1 to 0, its change the short
        // way round, so the seam doesn't pick the smallest mipmap.
        float u2 = fract(uv.x + 0.5);
        float dx2 = dFdx(u2);
        float dy2 = dFdy(u2);
        dx.x = abs(dx2) < abs(dx.x) ? dx2 : dx.x;
        dy.x = abs(dy2) < abs(dy.x) ? dy2 : dy.x;
    }
    // An sRGB texture: it reads (and filters) in linear light.
    return textureGrad(body_tex, uv, dx, dy).rgb;
}

void main() {
    vec3 to_eye = cam - v_world;
    float t = length(to_eye);
    vec3 v = to_eye / max(t, 1e-6);
    vec3 d = -v;

    if (kind == 1) {
        if (textured == 1) {
            // The picture's cut-out, grown by the outline's reach.
            float a = texture(tex, v_uv).a;
            for (int i = 0; i < 8; i++) {
                float t = float(i) * 0.7853982;
                a = max(a, texture(tex, v_uv + v_reach * vec2(cos(t), sin(t))).a);
            }
#ifdef CUTOUT
            if (a < 0.5) {
                discard;
            }
#endif
        }
        frag = vec4(INK, 1.0);
        return;
    }
    if (kind == 2) {
        float fine = grid_lines(v_world.xz);
        float tens = grid_lines(v_world.xz * 0.1);
        float fade = 1.0 - smoothstep(grid_far * 0.25, grid_far, t);
        frag = vec4(INK, max(fine * 0.16, tens * 0.38) * fade);
        return;
    }

    vec3 base = albedo;
    if (mapping >= 0) {
        base = body_colour();
    }
    if (textured == 1) {
        vec4 t = texture(tex, v_uv);
#ifdef CUTOUT
        if (t.a < 0.5) {
            discard;
        }
#endif
        base = to_linear(t.rgb / t.a);
    }

    vec3 n = normalize(v_normal);
    if (!gl_FrontFacing) {
        n = -n;
    }
    float gloss_amt = gloss;
    float shine_amt = shine;
    if (terrain == 1) {
        // The tracer's band_weights: slope from the world normal; the skirt
        // and bottom are cliffs.
        // A lattice's mirrored half measures its slope from -y.
        float slope = degrees(acos(clamp(v_mirror > 0.5 ? -n.y : n.y, -1.0, 1.0)));
        float wc = v_top > 0.5 ? smoothstep(cliff_slope - 5.0, cliff_slope + 5.0, slope) : 1.0;
        float wp = smoothstep(snow_line - 0.05, snow_line + 0.05, v_height) * (1.0 - wc);
        base = mix(mix(flats, cliffs, wc), peaks, wp);
        gloss_amt = mix(mix(band_gloss.x, band_gloss.y, wc), band_gloss.z, wp);
        shine_amt = mix(mix(band_shine.x, band_shine.y, wc), band_shine.z, wp);
    }
    float kd = (1.0 - mirror) * (1.0 - clear);
    float t_amt = clear * (1.0 - mirror);
    // Mirror and see-through read as glossier.
    float shiny = max(mirror, clear);
    float g = max(gloss_amt, 0.8 * shiny);
    float sh = mix(max(shine_amt, 1.0), max(shine_amt, 96.0), shiny);

    vec3 diffuse = ambient;
    vec3 spec = vec3(0.0);
    for (int i = -1; i < lamps; i++) {
        vec3 l;
        vec3 col;
        if (i < 0) {
            l = sun_dir;
            col = sun_light;
        } else {
            vec3 to = lamp_pos[i] - v_world;
            float dist = length(to);
            l = to / max(dist, 1e-6);
            col = lamp_colour[i] / (1.0 + pow(dist / lamp_range[i], 2.0))
                * cone_fade(i, -l);
        }
        // A picture is a two-sided card (R34): lit from either side.
        vec3 nl_n = (textured == 1 && dot(n, l) < 0.0) ? -n : n;
        float nl = dot(nl_n, l);
        if (nl <= 0.0) {
            continue;
        }
        diffuse += col * nl;
        if (g > 0.0) {
            vec3 h = normalize(l + v);
            spec += col * g * pow(max(dot(nl_n, h), 0.0), sh);
        }
    }

    // Reflections see the sky only.
    vec3 env = sky_background(reflect(d, n));
    float fres = 0.04 + 0.96 * pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
    vec3 c = base * diffuse * kd + spec;
    c += env * mix(vec3(1.0), base, metal) * mirror;
    c += env * t_amt * fres;
    // A lighter tint of the body colour, so glass and water still show it.
    c += base * diffuse * t_amt * 0.3;
    float a = 1.0 - 0.75 * t_amt * (1.0 - fres);
    if (opacity >= 0.0) {
        a = opacity;
    }

    c = sky_haze(c, d, t);
    if (fade_r > 0.0) {
        float k = smoothstep(0.4 * fade_r, fade_r, length(v_world.xz - cam.xz));
        c = mix(c, sky_haze(sky_background(d), d, -1.0), k);
    }
    frag = vec4(to_srgb(c), a);
}
