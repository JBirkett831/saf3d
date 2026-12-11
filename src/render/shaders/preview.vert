// Shared by every 3D preview program. preview.rs puts the version line and
// precision in front. Meshes go through `model` (object to world) and
// `mvp` (the view's view-projection); the sky and the screen-space lines
// use an identity `model` and an `mvp` that maps straight to clip space.
in vec3 pos;
in vec3 nrm;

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

out vec3 v_world;
out vec3 v_normal;

void main() {
    vec4 w = model * vec4(pos, 1.0);
    vec3 n = normal_mat * nrm;
    v_normal = n;
    if (outline > 0.0) {
        float depth = (mvp * w).w;
        vec3 r = w.xyz - centre;
        vec3 dir = flat_outline > 0.0 ? r / max(length(r), 1e-6) : n / max(length(n), 1e-6);
        w.xyz += dir * outline * depth;
    }
    v_world = w.xyz;
    gl_Position = mvp * w;
    if (outline > 0.0 && flat_outline > 0.0) {
        gl_Position.z += 2e-4 * gl_Position.w;
    }
}
