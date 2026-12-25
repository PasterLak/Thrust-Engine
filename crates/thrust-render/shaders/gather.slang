#define THRUST_SINGLE_BOUNCE
static const bool SINGLE_BOUNCE = true;
#include "bounce.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= (frame->size + 1) / 2)) return;
    uint2 pixel = uint2(gatherPixel(frame, int2(id.xy)));
    float distance = images[frame->depth][pixel].r;
    if (distance >= FAR) {
        images[frame->filterB][id.xy] = float4(0.0);
        return;
    }
    Random random = Random(pixel, frame->index, 2);
    float4 normals = images[frame->normals][pixel];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float3 origin = offsetOrigin(worldPosition(frame, pixel, distance), normal, distance);
    uint rays = (frame->features & USE_MORE_RAYS) != 0 ? 2 : 1;
    float3 indirect = float3(0.0);
    for (uint ray = 0; ray < rays; ray++) indirect += gather(frame, origin, normal, shading, random) / float(rays);
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = skyAmbient(frame, shading) * 0.4;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    images[frame->filterB][id.xy] = float4(indirect, 1.0);
}
