in vec2 letterUv;
flat in vec4 color;
uniform sampler2D sourceMap;
out vec4 result;

void main() {
    result = vec4(color.rgb, color.a * texture(sourceMap, letterUv).r);
}
