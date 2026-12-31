#include "shadow_common.slang"
#include "shadows.slang"

static const uint QUADS = 32;

[shader("mesh")]
[numthreads(32, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<ShadowCorner, QUADS * 4> corners, OutputIndices<uint3, QUADS * 2> triangles) {
    SunHead* sun = push.frame->sun;
    uint first = group.x * QUADS;
    uint count = min(sun->dirty - min(first, sun->dirty), QUADS);
    SetMeshOutputCounts(count * 4, count * 2);
    if (thread >= count) return;
    float2 corner = sunCorner(sun->drawing[first + thread]);
    for (uint i = 0; i < 4; i++) {
        float2 spot = (corner + float2(uint2(i & 1, i >> 1)) * SUN_PAGE) / (float2(SUN_GRID) * SUN_PAGE) * 2.0 - 1.0;
        corners[thread * 4 + i].position = float4(spot, 0.0, 1.0);
        corners[thread * 4 + i].uv = float2(0.0);
        corners[thread * 4 + i].albedo = 0;
        corners[thread * 4 + i].footprint = 0.0;
    }
    triangles[thread * 2] = uint3(0, 1, 2) + thread * 4;
    triangles[thread * 2 + 1] = uint3(2, 1, 3) + thread * 4;
}
