#include "dialect.slang"
[[vk::binding(0, 1)]] Texture2D<uint4> splatMap;

ivec2 splatSize() {
    uint wide, high;
    splatMap.GetDimensions(wide, high);
    return ivec2(int(wide), int(high));
}

uvec4 splatTexel(ivec2 spot) { return splatMap.Load(int3(spot, 0)); }

#include "splat.glsl"
#include "blot.glsl"

struct SplatOut {
    float4 position : SV_Position;
    float2 corner;
    float4 tone;
};

[shader("vertex")]
SplatOut splatVertex([[vk::location(0)]] uint chosen, int number : SV_VulkanVertexID) {
    Blob blob = splatBlob(int(chosen), number, call.lens, call.rows[0].xy);
    SplatOut output;
    output.position = blob.tone.a <= 0.0 ? vec4(2.0, 2.0, 2.0, 1.0) : reversed(blob.place);
    output.corner = blob.corner;
    output.tone = blob.tone;
    return output;
}

[shader("fragment")]
float4 splatFragment(SplatOut input) : SV_Target {
    return splatPicture(input.corner, input.tone);
}
