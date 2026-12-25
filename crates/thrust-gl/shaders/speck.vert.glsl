layout(location = 0) in vec4 birth;
layout(location = 1) in vec4 thrown;
layout(location = 2) in vec4 lit;
layout(location = 3) in vec4 sort;

out vec2 corner;
out vec3 glowing;
out vec3 lighted;
out float opacity;
flat out int form;

void main() {
    corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1)) * 2.0 - 1.0;
    Flown flown = fly(birth, thrown, lit, sort, corner);
    glowing = flown.glowing;
    lighted = flown.lighted;
    opacity = flown.opacity;
    form = flown.form;
    gl_Position = flown.shown ? frame.viewProjection * vec4(flown.world, 1.0) : vec4(0.0, 0.0, 2.0, 1.0);
}
