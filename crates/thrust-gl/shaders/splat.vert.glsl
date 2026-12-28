layout(location = 0) in uint chosen;

uniform mat4 board;
uniform vec3 texel;

out vec2 corner;
out vec4 tone;

void main() {
    Blob blob = splatBlob(int(chosen), gl_VertexID, board, texel.xy);
    corner = blob.corner;
    tone = blob.tone;
    gl_Position = blob.place;
}
