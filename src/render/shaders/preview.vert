// Shared by every 3D preview program. preview.rs puts the version line and
// precision in front. Meshes go through `model` (object to world) and
// `mvp` (the view's view-projection); the sky and the screen-space lines
// use an identity `model` and an `mvp` that maps straight to clip space.
in vec3 pos;
in vec3 nrm;
in vec2 uv;               // a picture's; zeros for the rest

uniform mat4 mvp;
uniform mat4 model;
uniform mat3 normal_mat;  // inverse transpose of model's 3x3
uniform vec3 cam;         // world position of the eye
// The selection outline: grow by this many world units per unit of depth,
// so it is the same number of pixels wide everywhere (0: no outline).
uniform float outline;
// A flat shape's outline grows out from `centre` in its own plane, and sits
// just behind the shape so the shape covers its middle.
uniform float flat_outline;
uniform vec3 centre;
// A picture's change in uv per object-space x and y (zero for the rest), so
// its outline keeps the picture in place as it grows.
uniform vec2 uv_per_unit;
// 1: a terrain. `pos` is then its fixed slab over x, z in [-1, 1]: y is 1
// where the height from `heights` applies and 0 on the base, and a zero
// `nrm` marks the top, whose normal comes from the heights too.
uniform highp int terrain;
// 1: a lattice's second draw, mirrored in y = 0 (y and the normals flip).
uniform highp int lattice;
uniform highp sampler2D heights;  // R32F, one texel per grid point (highp: read at full float)

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
// How far the outline reaches, in uv (zero when not an outline).
out vec2 v_reach;
// 1 on a terrain's top (0 on its skirt and bottom, and everything else).
out float v_top;
// A terrain's object-space height.
out float v_height;
// 1 on a lattice's mirrored half.
out float v_mirror;
// The object-space point and normal, for a picture texture's mapping.
out vec3 v_obj;
out vec3 v_obj_n;

float height_at(ivec2 c) {
    return texelFetch(heights, c, 0).r;
}

void main() {
    vec3 p = pos;
    vec3 on = nrm;
    v_top = 0.0;
    v_height = 0.0;
    v_mirror = 0.0;
    if (terrain == 1) {
        int last = textureSize(heights, 0).x - 1;
        ivec2 c = clamp(ivec2(floor((pos.xz + 1.0) * 0.5 * float(last) + 0.5)),
                        ivec2(0), ivec2(last));
        p.y = pos.y * max(height_at(c), 0.0);
        v_height = p.y;
        if (nrm == vec3(0.0)) {
            // Heights::normal's central differences (one-sided at the
            // edge), in object space; normal_mat then gives the world
            // normal at the object's size (R36).
            ivec2 a = max(c - 1, ivec2(0));
            ivec2 b = min(c + 1, ivec2(last));
            float cell = 2.0 / float(last);
            float dhx = (height_at(ivec2(b.x, c.y)) - height_at(ivec2(a.x, c.y)))
                / (float(b.x - a.x) * cell);
            float dhz = (height_at(ivec2(c.x, b.y)) - height_at(ivec2(c.x, a.y)))
                / (float(b.y - a.y) * cell);
            on = vec3(-dhx, 1.0, -dhz);
            v_top = 1.0;
        }
        if (lattice == 1) {
            p.y = -p.y;
            on.y = -on.y;
            v_mirror = 1.0;
        }
    }
    v_obj = p;
    v_obj_n = on;
    vec4 w = model * vec4(p, 1.0);
    vec3 n = normal_mat * on;
    v_normal = n;
    v_uv = uv;
    v_reach = vec2(0.0);
    if (outline > 0.0) {
        float depth = (mvp * w).w;
        vec3 r = w.xyz - centre;
        vec3 dir = flat_outline > 0.0 ? r / max(length(r), 1e-6) : n / max(length(n), 1e-6);
        vec3 grow = dir * outline * depth;
        w.xyz += grow;
        // The model's x and y axes are at right angles (turn and size), so
        // a move in their plane splits into object x and y like this.
        vec3 ax = model[0].xyz;
        vec3 ay = model[1].xyz;
        vec2 per_world = vec2(1.0 / max(length(ax), 1e-6), 1.0 / max(length(ay), 1e-6));
        v_uv += vec2(dot(grow, ax), dot(grow, ay)) * per_world * per_world * uv_per_unit;
        v_reach = outline * depth * per_world * abs(uv_per_unit);
    }
    v_world = w.xyz;
    gl_Position = mvp * w;
    if (outline > 0.0 && flat_outline > 0.0) {
        gl_Position.z += 2e-4 * gl_Position.w;
    }
}
