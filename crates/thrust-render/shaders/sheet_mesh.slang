#include "sheet_draw.slang"

static const uint PER_GROUP = 64;

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<MarkCorner, 256> corners,
          OutputIndices<uint3, 128> triangles) {
    uint first = (group.y * 256 + group.x) * PER_GROUP;
    uint count = first < push.stepSize ? min(push.stepSize - first, PER_GROUP) : 0;
    SetMeshOutputCounts(max(count * 4, FEWEST_TRIANGLES * 3), max(count * 2, FEWEST_TRIANGLES));
    if (count == 0 && thread < FEWEST_TRIANGLES) {
        MarkCorner nothing = {};
        for (uint i = 0; i < 3; i++) corners[i] = nothing;
        triangles[0] = uint3(0, 1, 2);
    }
    if (thread >= count) return;
    uint item = first + thread + 1;
    Mark mark = sheetMarks()[item];
    float2 size = float2(push.filterShadow & 0xffff, push.filterShadow >> 16);
    float2 reach = mark.half + 1.0 + (mark.kind == TEXT ? mark.border : 0.0);
    float2 across = abs(mark.axis) * reach.x + abs(mark.axis.yx) * reach.y;
    float4 clip = float4(unpackSides(mark.clip));
    bool seen = all(mark.center + across > clip.xy) && all(mark.center - across < min(clip.zw, size));
    for (uint i = 0; i < 4; i++) {
        float2 local = float2((i & 1) != 0 ? reach.x : -reach.x, (i >> 1) != 0 ? reach.y : -reach.y);
        float2 place = mark.center + mark.axis * local.x + float2(-mark.axis.y, mark.axis.x) * local.y;
        MarkCorner corner;
        corner.position = screenUp(seen ? float4(place / size * 2.0 - 1.0, 0.5, 1.0) : float4(0.0, 0.0, 0.0, 1.0));
        corner.local = local;
        corner.item = item;
        corners[thread * 4 + i] = corner;
    }
    uint base = thread * 4;
    triangles[thread * 2] = uint3(base, base + 1, base + 2);
    triangles[thread * 2 + 1] = uint3(base + 2, base + 1, base + 3);
}
