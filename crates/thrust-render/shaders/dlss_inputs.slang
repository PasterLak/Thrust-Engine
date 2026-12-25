#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float3 direction = primaryDirection(frame, pixelUv(frame, id.xy));
    float ahead = distance * dot(direction, frame->forward);
    if ((frame->features & USE_RECONSTRUCTION) != 0) {
        images[push.target][id.xy] = float4(min(ahead, 20000.0));
        return;
    }
    images[push.target][id.xy] = float4(distance >= FAR ? 0.0 : saturate(0.05 / max(ahead, 0.05)));
}
