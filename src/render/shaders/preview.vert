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

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
// How far the outline reaches, in uv (zero when not an outline).
out vec2 v_reach;

void main() {
    vec4 w = model * vec4(pos, 1.0);
    vec3 n = normal_mat * nrm;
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
