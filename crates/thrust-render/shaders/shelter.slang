#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint step = frame->index & 63;
    uint2 pixel = frame->reset != 0 ? id.xy : id.xy * 8 + uint2(step & 7, step >> 3);
    uint2 size;
    images[frame->shelter].GetDimensions(size.x, size.y);
    float2 p = ((float2(pixel) + 0.5) / float2(size) - 0.5) * SHELTER_EXTENT;
    RayDesc ray = { float3(p.x, 300.0, p.y), 0.0, float3(0.0, -1.0, 0.0), 600.0 };
    RayQuery<RAY_FLAG_CULL_NON_OPAQUE> query;
    query.TraceRayInline(rayScene, RAY_FLAG_NONE, 1, ray);
    query.Proceed();
    float height = query.CommittedStatus() == COMMITTED_TRIANGLE_HIT ? 300.0 - query.CommittedRayT() : -100.0;
    images[frame->shelter][pixel] = float4(height);
}
