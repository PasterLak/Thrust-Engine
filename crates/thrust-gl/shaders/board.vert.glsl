uniform mat4 board;
out vec2 corner;

void main() {
    corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    gl_Position = board * vec4(corner - 0.5, 0.0, 1.0);
}
