layout(location = 0) in vec4 place;
layout(location = 1) in vec4 source;
layout(location = 2) in vec4 tint;
uniform vec3 texel;
out vec2 letterUv;
flat out vec4 color;

void main() {
    vec2 corner = vec2(gl_VertexID & 1, gl_VertexID >> 1);
    vec2 point = (place.xy + corner * place.zw) * texel.xy * 2.0 - 1.0;
    letterUv = (source.xy + corner * source.zw) * 65535.0 * texel.z;
    color = tint;
    gl_Position = vec4(point.x, -point.y, 0.0, 1.0);
}
