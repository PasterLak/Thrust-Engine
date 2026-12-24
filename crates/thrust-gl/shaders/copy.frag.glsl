uniform sampler2D sourceMap;
uniform vec3 texel;

in vec2 screenUv;

out vec4 picture;

void main() {
    vec3 center = texture(sourceMap, screenUv).rgb;
    if (texel.z > 0.0) {
        vec3 ring = texture(sourceMap, screenUv + vec2(texel.x, 0.0)).rgb + texture(sourceMap, screenUv - vec2(texel.x, 0.0)).rgb;
        ring += texture(sourceMap, screenUv + vec2(0.0, texel.y)).rgb + texture(sourceMap, screenUv - vec2(0.0, texel.y)).rgb;
        center = clamp(center + (center - ring * 0.25) * texel.z, 0.0, 1.0);
    }
    picture = vec4(center, 1.0);
}
