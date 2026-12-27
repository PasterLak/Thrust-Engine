uniform sampler2D albedoMap;
uniform sampler2D armMap;
uniform sampler2D normalMap;
uniform sampler2D skyMap;
uniform sampler2D sourceMap;
uniform sampler2DArrayShadow shadowMap;
uniform usampler2D cellMap;
uniform sampler2D shelterMap;
uniform samplerCube probeMap;
uniform sampler2D mirrorMap;
uniform sampler2DArrayShadow lampShadowMap;

vec4 albedoTexel(vec2 uv) {
    return texture(albedoMap, uv);
}

vec4 albedoTexelAt(vec2 uv, float lod) {
    return textureLod(albedoMap, uv, lod);
}

vec3 armTexel(vec2 uv) {
    return texture(armMap, uv).rgb;
}

vec2 normalTexel(vec2 uv) {
    return texture(normalMap, uv).rg;
}

vec3 skyTexel(vec2 uv, float lod) {
    return textureLod(skyMap, uv, lod).rgb;
}

vec3 sourceTexel(vec2 uv) {
    return texture(sourceMap, uv).rgb;
}

vec4 overlayTexel(vec2 uv) {
    return texture(sourceMap, vec2(uv.x, 1.0 - uv.y));
}

float shadowTexel(int layer, vec3 spot) {
    return texture(shadowMap, vec4(spot.xy, float(layer), spot.z));
}

vec4 probeTexel(vec3 toward, float lod) {
    return textureLod(probeMap, toward, lod);
}

vec3 mirrorTexel(vec2 uv) {
    return texture(mirrorMap, uv).rgb;
}

float lampShadowTexel(int layer, vec3 spot) {
    return texture(lampShadowMap, vec4(spot.xy, float(layer), spot.z));
}

#ifdef SOFT_SHADOWS
uniform sampler2DArray plainShadowMap;

float shadowDepthTexel(int layer, vec2 uv) {
    return textureLod(plainShadowMap, vec3(uv, float(layer)), 0.0).r;
}
#endif

uniform sampler2D depthMap;
uniform sampler2D occlusionMap;

float depthTexel(ivec2 spot) {
    return texelFetch(depthMap, spot, 0).r;
}

float sourceStill(vec2 uv) {
    return texture(sourceMap, uv).a;
}

vec4 occlusionTexel(ivec2 spot) {
    return texelFetch(occlusionMap, spot, 0);
}

ivec2 occlusionSize() {
    return textureSize(occlusionMap, 0);
}

#ifdef FAR_SHADE
uniform sampler2DArrayShadow farShadeMap;

float farShadeTexel(vec3 spot) {
    return texture(farShadeMap, vec4(spot.xy, 0.0, spot.z));
}
#endif

vec4 shelterTexel(ivec2 spot) {
    return texelFetch(shelterMap, spot, 0);
}

uvec4 cellTexel(ivec2 spot) {
    return texelFetch(cellMap, spot, 0);
}
