// Flat screen-space marks: gizmo lines, light dots, the camera guide and
// its veil, and the finished render (textured). Positions are logical px;
// colours are sRGB with straight alpha.
in vec3 v_world;
out vec4 frag;

uniform vec4 colour;
uniform int textured;   // 1: show `tex` over `rect`
uniform vec4 rect;      // x, y, w, h in logical px, top left origin
uniform sampler2D tex;

void main() {
    if (textured == 1) {
        vec2 uv = (v_world.xy - rect.xy) / rect.zw;
        frag = vec4(texture(tex, uv).rgb, colour.a);
        return;
    }
    frag = colour;
}
