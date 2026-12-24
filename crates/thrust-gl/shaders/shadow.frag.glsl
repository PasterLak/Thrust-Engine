#ifdef CUTOUT
layout(std140) uniform Surface {
    vec3 tint;
    float emissive;
    float roughnessScale;
    float metalScale;
    float uvScale;
    float cutoff;
    uint flags;
};

uniform sampler2D albedoMap;
#endif

in vec2 surfaceUv;

void main() {
#ifdef CUTOUT
    if (texture(albedoMap, surfaceUv * uvScale).a < 0.5) discard;
#endif
}
