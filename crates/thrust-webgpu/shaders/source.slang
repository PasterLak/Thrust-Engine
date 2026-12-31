[[vk::binding(0, 1)]] SamplerState smoothSource;
[[vk::binding(1, 1)]] Texture2D<float4> sourceMap;
[[vk::binding(2, 1)]] DepthTexture2D depthMap;
[[vk::binding(3, 1)]] Texture2D<float4> occlusionMap;

vec4 sourceAt(vec2 uv) { return sourceMap.SampleLevel(smoothSource, vec2(uv.x, 1.0 - uv.y), 0.0); }
vec3 sourceTexel(vec2 uv) { return sourceAt(uv).rgb; }
float sourceStill(vec2 uv) { return sourceAt(uv).a; }
vec4 overlayTexel(vec2 uv) { return sourceAt(uv); }

ivec2 occlusionSize() {
    uint wide, high;
    occlusionMap.GetDimensions(wide, high);
    return ivec2(int(wide), int(high));
}

vec4 occlusionTexel(ivec2 spot) { return occlusionMap.Load(int3(spot.x, occlusionSize().y - 1 - spot.y, 0)); }

float depthTexel(ivec2 spot) {
    uint wide, high;
    depthMap.GetDimensions(wide, high);
    return 1.0 - depthMap.Load(int3(spot.x, int(high) - 1 - spot.y, 0));
}
