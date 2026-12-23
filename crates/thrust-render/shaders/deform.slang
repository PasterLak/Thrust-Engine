#include "common.slang"

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    DeformRecord record = frame->deforms[push.source];
    if (id.x >= record.count) return;
    float3* earlier = (float3*)((uint*)record.target + record.earlier / 4);
    earlier[id.x] = record.target[id.x].position;
    record.target[id.x] = record.sources[push.target][id.x];
}
