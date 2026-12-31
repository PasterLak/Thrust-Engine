#include "clusters.slang"
#include "shadows.slang"

void want(Frame* frame, float3 position, uint coarser) {
    SunHead* sun = frame->sun;
    float2 flat = sunFlat(sun, position);
    for (uint level = min(sunLevel(frame, position) + coarser, SUN_LEVELS - 1); level < SUN_LEVELS; level++) {
        float2 local = sunCell(sun, flat, level);
        if (any(local < 0.0) || any(local >= float(SUN_SIDE))) continue;
        uint entry = sunEntry(sun, level, int2(local));
        if (sun->seen[entry] != sun->turn) sun->seen[entry] = sun->turn;
        return;
    }
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    static const float FARTHEST_AIR = 600.0;
    static const uint STRIDE = 4;
    Frame* frame = push.frame;
    uint turn = frame->sun->turn;
    uint2 pixel = id.xy * STRIDE + uint2(turn * 5 & 3, (turn >> 2) * 3 + turn * 2 & 3);
    if (any(pixel >= frame->size)) return;
    float2 uv = (float2(pixel) + 0.5) / float2(frame->size);
    float3 direction = primaryDirection(frame, uv);
    float stored = textures[frame->drawnDepth].Load(int3(pixel, 0)).r;
    float distance = stored > 0.0 ? NEAR_PLANE / (stored * max(dot(direction, frame->forward), 1e-3))
                                  : abs(textures[frame->previousDepth].SampleLevel(samplers[1], uv, 0.0).r);
    if (distance < FAR * 0.9) want(frame, frame->eye + direction * distance, 0);
    if (lane != 0) return;
    float last = min(distance, FARTHEST_AIR);
    for (float along = 1.0; along < last; along *= 1.5) want(frame, frame->eye + direction * along, SUN_AIR_COARSER);
}
