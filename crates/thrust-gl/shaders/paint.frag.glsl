in vec2 letterUv;
in vec2 artPlace;
flat in vec2 kind;
flat in vec4 color;
uniform sampler2D sourceMap;
uniform sampler2D artMap;
out vec4 result;

void main() {
    if (kind.x > 0.5) {
        vec2 at = mix(artPlace, floor(artPlace) + 0.5, kind.y);
        vec4 art = textureLod(artMap, at / vec2(textureSize(artMap, 0)), 0.0);
        result = color * vec4(art.rgb / max(art.a, 0.002), art.a);
    } else {
        result = vec4(color.rgb, color.a * textureLod(sourceMap, letterUv, 0.0).r);
    }
}
