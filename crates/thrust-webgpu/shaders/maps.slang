#include "space.glsl"

[[vk::binding(1, 0)]] ConstantBuffer<Lamps> lamps;
[[vk::binding(2, 0)]] SamplerState smoothly;
[[vk::binding(4, 0)]] SamplerComparisonState compared;
[[vk::binding(5, 0)]] Texture2D<float4> skyMap;
[[vk::binding(6, 0)]] DepthTexture2DArray shadowMap;
[[vk::binding(7, 0)]] Texture2D<uint4> cellMap;
[[vk::binding(8, 0)]] Texture2D<float4> shelterMap;
[[vk::binding(9, 0)]] TextureCube<float4> probeMap;
[[vk::binding(10, 0)]] Texture2D<float4> mirrorMap;
[[vk::binding(11, 0)]] DepthTexture2DArray lampShadowMap;
[[vk::binding(13, 0)]] Texture2D<float4> occlusionMap;
[[vk::binding(14, 0)]] ConstantBuffer<Globes> globes;

vec3 skyTexel(vec2 uv, float lod) { return skyMap.SampleLevel(smoothly, uv, lod).rgb; }
vec4 probeTexel(vec3 toward, float lod) { return probeMap.SampleLevel(smoothly, vec3(toward.x, -toward.y, toward.z), lod); }
vec3 mirrorTexel(vec2 uv) { return mirrorMap.SampleLevel(smoothly, vec2(uv.x, 1.0 - uv.y), 0.0).rgb; }
uvec4 cellTexel(ivec2 spot) { return cellMap.Load(int3(spot, 0)); }
vec4 shelterTexel(ivec2 spot) { return shelterMap.Load(int3(spot, 0)); }
float layered(DepthTexture2DArray map, int layer, vec3 spot) {
    return map.SampleCmpLevelZero(compared, vec3(spot.x, 1.0 - spot.y, float(layer)), spot.z);
}
float shadowTexel(int layer, vec3 spot) { return layered(shadowMap, layer, spot); }
float lampShadowTexel(int layer, vec3 spot) { return layered(lampShadowMap, layer, spot); }
float shadowDepthTexel(int layer, vec2 uv) {
    uint wide, high, layers;
    shadowMap.GetDimensions(wide, high, layers);
    vec2 size = vec2(float(wide), float(high));
    ivec2 spot = ivec2(clamp(vec2(uv.x, 1.0 - uv.y) * size, vec2(0.0), size - 1.0));
    return shadowMap.Load(int4(spot, layer, 0));
}
ivec2 occlusionSize() {
    uint wide, high;
    occlusionMap.GetDimensions(wide, high);
    return ivec2(int(wide), int(high));
}
vec4 occlusionTexel(ivec2 spot) { return occlusionMap.Load(int3(spot.x, occlusionSize().y - 1 - spot.y, 0)); }
