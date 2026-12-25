#define THRUST_SINGLE_BOUNCE
static const bool SINGLE_BOUNCE = true;
#include "gather.slang"
#include "gather_cells.slang"

float3 bounced(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    if (!hit.valid) return skyRadiance(frame, direction, 3.0);
    Surface nearest;
    return bouncedLight(frame, hit, origin, direction, random, nearest);
}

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
    for (uint ray = 0; ray < rays; ray++) indirect += bounced(frame, origin, normal, shading, random) / float(rays);
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = skyAmbient(frame, shading) * 0.4;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    images[frame->filterB][id.xy] = float4(indirect, 1.0);
}
