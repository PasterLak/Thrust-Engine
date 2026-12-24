#include "clusters.slang"

static const uint SIDE = 32;
groupshared float tile[SIDE * SIDE];

[shader("compute")]
[numthreads(32, 32, 1)]
void main(uint3 id: SV_DispatchThreadID, uint3 local: SV_GroupThreadID) {
    Frame* frame = push.frame;
    RasterHead* head = frame->raster;
    if (all(id.xy == 0)) {
        for (uint list = 0; list < 2; list++) head->drawnBefore[list] = head->drawn[list];
    }
    uint2 first = id.xy * frame->size / PYRAMID_SIZE;
    uint2 end = max(((id.xy + 1) * frame->size + PYRAMID_SIZE - 1) / PYRAMID_SIZE, first + 1);
    float farthest = 1.0;
    for (uint y = first.y; y < end.y; y++) {
        for (uint x = first.x; x < end.x; x++) farthest = min(farthest, textures[frame->drawnDepth].Load(int3(x, y, 0)).r);
    }
    head->pyramid[id.y * PYRAMID_SIZE.x + id.x] = farthest;
    tile[local.y * SIDE + local.x] = farthest;
    uint start = 0;
    for (uint level = 1; level < PYRAMID_LEVELS; level++) {
        start += (PYRAMID_SIZE.x >> (level - 1)) * (PYRAMID_SIZE.y >> (level - 1));
        GroupMemoryBarrierWithGroupSync();
        uint step = 1u << level;
        if (any((local.xy & (step - 1)) != 0)) continue;
        uint corner = local.y * SIDE + local.x;
        uint half = step / 2;
        float lowest = min(min(tile[corner], tile[corner + half]), min(tile[corner + half * SIDE], tile[corner + half * SIDE + half]));
        tile[corner] = lowest;
        uint2 texel = id.xy >> level;
        head->pyramid[start + texel.y * (PYRAMID_SIZE.x >> level) + texel.x] = lowest;
    }
}
