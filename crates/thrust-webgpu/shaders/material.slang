[[vk::binding(0, 1)]] ConstantBuffer<Surface> surface;
[[vk::binding(1, 1)]] SamplerState repeated;
[[vk::binding(2, 1)]] Texture2D<float4> albedoMap;
[[vk::binding(3, 1)]] Texture2D<float4> armMap;
[[vk::binding(4, 1)]] Texture2D<float4> normalMap;

vec4 albedoTexel(vec2 uv) { return albedoMap.Sample(repeated, uv); }
vec4 albedoTexelAt(vec2 uv, float lod) { return albedoMap.SampleLevel(repeated, uv, lod); }
vec3 armTexel(vec2 uv) { return armMap.Sample(repeated, uv).rgb; }
vec2 normalTexel(vec2 uv) { return normalMap.Sample(repeated, uv).rg; }
