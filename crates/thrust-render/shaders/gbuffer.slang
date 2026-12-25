#include "primary.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    storePrimary(frame, id.xy, resolvePrimary(frame, id.xy, uv, primaryDirection(frame, uv)));
}
