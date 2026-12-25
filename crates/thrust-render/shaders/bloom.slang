#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint2 size = (frame->outputSize + 3) / 4;
    if (any(id.xy >= size)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(size);
    float3 bloom = float3(0.0);
    float aspect = float(frame->outputSize.x) / float(frame->outputSize.y);
    for (int level = 2; level <= 6; level++) {
        float radius = 0.7 * exp2(float(level)) / float(frame->outputSize.x);
        float3 tap = float3(0.0);
        for (int i = 0; i < 4; i++) {
            float2 offset = float2((i & 1) * 2 - 1, (i >> 1) * 2 - 1) * radius;
            offset.y *= aspect;
            float3 found = textures[frame->resolved].SampleLevel(samplers[1], uv + offset, float(level)).rgb;
            tap += STUDIO ? max(found - 1.1, 0.0) : found;
        }
        bloom += tap * 0.25;
    }
    images[push.target][id.xy] = float4(bloom, 1.0);
}
